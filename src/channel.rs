use std::collections::{BTreeMap, HashMap};

use crate::contract::{ContractKind, Ends, Found, Level, Link, Pair, Reading, Related, Role, Site};
use crate::document;
use crate::entry::EntryKind;
use crate::index::{self, Binding, Consumer, Export, Indexed, Provider, Publish};
use crate::resolve::Code;
use crate::shape::Shape;
use crate::workspace::Repository;
use meada_core::export::UnreadCause;
use meada_core::marks::Fact;

mod aws;
mod csharp;
mod go;
mod java;
mod message;
mod python;
mod rust;
mod ts;
use message::{Handler, Message, Side};

pub struct Channel;

const SIDES: (&str, &str) = ("producer", "consumer");

const PREFIX: &str = "channel::";

// ponytail: AMQP 0-9-1 exchange/queue names and routing keys are short strings, at most 255 bytes.
const AMQP_ROUTING_MAX: usize = 255;

pub(crate) fn amqp_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= AMQP_ROUTING_MAX && !name.chars().any(char::is_control)
}

pub(crate) fn topology_pattern<'a>(exchange: &str, key: &'a str) -> Option<&'a str> {
    if key.len() > AMQP_ROUTING_MAX {
        return None;
    }
    match exchange {
        "topic" => Some(key),
        "direct" if !key.contains(['*', '#']) => Some(key),
        "fanout" => Some("#"),
        _ => None,
    }
}

// ponytail: broker clusters are not modelled, so one name of one broker kind is one channel
// across the workspace; a connection identity in the contract would split them.
pub fn contract(broker: &str, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{PREFIX}{broker}::{name}"),
        None => format!("{PREFIX}{broker}"),
    }
}

struct Routes<'a> {
    pub bindings: Vec<&'a Binding>,
    pub publishes: Vec<&'a Publish>,
    pub subscriptions: Vec<&'a crate::iac::subscription::Subscription>,
}

impl<'a> Routes<'a> {
    pub fn new(exports: &'a [Export]) -> Self {
        Self {
            bindings: exports.iter().flat_map(|e| &e.bindings).collect(),
            publishes: exports.iter().flat_map(|e| &e.publishes).collect(),
            subscriptions: exports.iter().flat_map(|e| &e.subscriptions).collect(),
        }
    }

    pub fn reached(&self, publish: &Publish) -> BTreeMap<&'a str, (Level, String)> {
        let mut found = BTreeMap::new();
        for b in self.bindings.iter().copied() {
            if let Some(matched) = routed(publish, b) {
                strongest(&mut found, &b.contract, Candidate::new(matched, None));
            }
        }
        (found.into_iter())
            .map(|(queue, c)| (queue, (c.level, c.reason)))
            .collect()
    }
}

fn pattern_matches(pattern: &str, key: &str) -> bool {
    if pattern.len() > AMQP_ROUTING_MAX || key.len() > AMQP_ROUTING_MAX {
        return false;
    }
    let key = key.split('.').collect::<Vec<_>>();
    let mut previous = vec![false; key.len() + 1];
    previous[0] = true;
    for word in pattern.split('.') {
        let mut next = vec![false; key.len() + 1];
        if word == "#" {
            next[0] = previous[0];
            for i in 1..=key.len() {
                next[i] = previous[i] || next[i - 1];
            }
        } else {
            for i in 1..=key.len() {
                next[i] = previous[i - 1] && (word == "*" || word == key[i - 1]);
            }
        }
        previous = next;
    }
    previous[key.len()]
}

fn call(m: &Message) -> Site {
    Site::Call {
        path: m.path.clone(),
        index: m.call,
    }
}

fn parse(contract: &str) -> Option<(&str, Option<&str>)> {
    let rest = contract.strip_prefix(PREFIX)?;
    Some(match rest.split_once("::") {
        Some((broker, name)) => (broker, Some(name)),
        None => (rest, None),
    })
}

impl ContractKind for Channel {
    fn environment_name(
        &self,
        contract: &str,
        value: &str,
        operation: Option<&str>,
    ) -> Option<String> {
        if matches!(contract, "channel::servicebus" | "channel::eventhubs") {
            return crate::contract::azure::sdk::environment_name(contract, value);
        }
        if contract == "channel::pubsub" {
            let name = crate::contract::gcp::sdk::environment_name(value, operation)?;
            return Some(format!("channel::pubsub::{name}"));
        }
        crate::contract::environment_name(contract, value)
    }

    fn environment_identity(
        &self,
        contract: &str,
        identity: &crate::contract::ReceiverIdentity,
        values: &dyn Fn(&str) -> Vec<crate::contract::EnvironmentValue>,
    ) -> Option<Vec<(String, String)>> {
        crate::contract::azure::sdk::environment_identity(contract, identity, values)
    }

    fn environment_target(&self, contract: &str, target: &str, operation: Option<&str>) -> bool {
        if contract == "channel::servicebus" {
            return target
                .strip_prefix("channel::servicebus::")
                .is_some_and(|name| crate::contract::azure::servicebus(name).is_some());
        }
        if contract == "channel::pubsub" {
            let Some(name) = target.strip_prefix("channel::pubsub::") else {
                return false;
            };
            return crate::contract::gcp::sdk::environment_target(name, operation);
        }
        target
            .rsplit_once("::")
            .is_some_and(|(prefix, _)| prefix == contract)
    }
    fn prefix(&self) -> &'static str {
        "channel"
    }

    fn flows_to_consumer(&self) -> bool {
        true
    }

    fn sides(&self) -> Option<(&'static str, &'static str)> {
        Some(SIDES)
    }

    fn related_sides<'e>(
        &self,
        exports: &'e [Export],
        export: &'e Export,
        contract: &str,
    ) -> Vec<Related<'e>> {
        let (producer, consumer) = SIDES;
        let routes = Routes::new(exports);
        let provided = (export.providers.iter())
            .filter(|p| p.contract != contract)
            .filter_map(|p| {
                Some(Related {
                    site: &p.site,
                    role: Role::Provider,
                    words: producer.into(),
                    matched: Some(shown(fits(&p.contract, contract, &p.site)?)),
                    shape: p.shape.as_ref(),
                })
            });
        let published = export.publishes.iter().filter_map(|q| {
            Some(Related {
                site: &q.site,
                role: Role::Provider,
                words: producer.into(),
                matched: Some(routes.reached(q).remove(contract)?),
                shape: None,
            })
        });
        let consumed = export.consumers.iter().filter_map(|c| {
            let own = c.contract.as_ref().filter(|own| *own != contract)?;
            Some(Related {
                site: &c.site,
                role: Role::Consumer,
                words: consumer.into(),
                matched: Some(shown(fits(contract, own, &c.site)?)),
                shape: c.shape.as_ref(),
            })
        });
        let bound = (export.bindings.iter())
            .filter(|b| b.contract == contract)
            .map(|b| Related {
                site: &b.site,
                role: Role::Binding,
                words: format!("binding {} {}", b.exchange, b.pattern),
                matched: None,
                shape: None,
            });
        let subscribed_producers = export.providers.iter().filter_map(|p| {
            Some(Related {
                site: &p.site,
                role: Role::Provider,
                words: format!("{producer} {}", crate::render::label(&p.site)),
                matched: Some(shown(subscribed(&p.contract, contract, &routes)?.0)),
                shape: p.shape.as_ref(),
            })
        });
        let subscribed_consumers = export.consumers.iter().filter_map(|c| {
            Some(Related {
                site: &c.site,
                role: Role::Consumer,
                words: consumer.into(),
                matched: Some(shown(
                    subscribed(contract, c.contract.as_deref()?, &routes)?.0,
                )),
                shape: c.shape.as_ref(),
            })
        });
        provided
            .chain(subscribed_producers)
            .chain(subscribed_consumers)
            .chain(published)
            .chain(consumed)
            .chain(bound)
            .collect()
    }

    fn unread_cause(&self, contract: &str) -> Option<UnreadCause> {
        matches!(parse(contract), Some((_, None))).then_some(UnreadCause::NameNotRead)
    }

    fn parts<'c>(&self, contract: &'c str) -> (Option<&'c str>, Option<&'c str>) {
        parse(contract).map_or((None, None), |(broker, name)| (Some(broker), name))
    }

    fn provisioned_group<'c>(&self, contract: &'c str) -> Option<&'c str> {
        let (broker, name) = parse(contract)?;
        name.filter(|n| !n.is_empty()).map(|_| broker)
    }

    fn status(&self, repository: &Repository, export: &Export, _links: &[Link]) -> Vec<String> {
        let made: std::collections::BTreeSet<&str> = (export.providers.iter())
            .filter_map(|p| p.client.as_deref())
            .chain(export.consumers.iter().filter_map(|c| c.client.as_deref()))
            .collect();
        (repository.config.channel_clients.iter())
            .filter(|c| !made.contains(c.call.as_str()))
            .map(|c| crate::msg::Msg::ChannelClientUnmatched { call: &c.call }.text())
            .collect()
    }

    fn extract(&self, code: &Code, indexed: &Indexed) -> Vec<Found> {
        let messages: Vec<Message> = [
            ts::messages(code, indexed),
            python::messages(code),
            rust::messages(code),
            go::messages(code, indexed.channel_clients),
            java::messages(code, indexed),
            csharp::messages(code),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut inline: HashMap<(&str, &str), (&str, Vec<&str>)> = HashMap::new();
        for m in &messages {
            if let Side::Consumer(Handler::Inline { path, def }) = &m.role {
                let (_, names) = inline.entry((path, def)).or_insert((m.broker, Vec::new()));
                if let Some(name) = m.name.as_deref().filter(|n| !names.contains(n)) {
                    names.push(name);
                }
            }
        }
        let mut found: Vec<_> = messages
            .iter()
            .map(|m| {
                let mut contract = Some(contract(m.broker, m.name.as_deref()));
                let (mut via, mut method) = (
                    m.environment
                        .as_deref()
                        .map(crate::image::environment::pending),
                    None,
                );
                let (role, site) = match &m.role {
                    Side::Producer => (Role::Provider, call(m)),
                    Side::Publish { exchange } => match &m.name {
                        Some(key) => {
                            (contract, via, method) =
                                (None, Some(exchange.clone()), Some(key.clone()));
                            (Role::Publish, call(m))
                        }
                        None => (Role::Provider, call(m)),
                    },
                    Side::Binding { exchange, pattern } => {
                        (via, method) = (Some(exchange.clone()), Some(pattern.clone()));
                        (Role::Binding, call(m))
                    }
                    Side::Consumer(Handler::Def { path, name }) => (
                        Role::Consumer,
                        Site::Def {
                            path: path.clone(),
                            name: name.clone(),
                        },
                    ),
                    Side::Consumer(Handler::Inline { path, def }) => {
                        let (broker, names) = &inline[&(path.as_str(), def.as_str())];
                        let name = std::iter::once(*broker).chain(names.iter().copied());
                        let name = name.collect::<Vec<_>>().join(" ");
                        let (path, def) = (path.clone(), def.clone());
                        (Role::Consumer, Site::Inline { path, def, name })
                    }
                };
                // A side an SDK reader found carries its `sdk-call` statement already.
                let read = |r: &Reading| Pair::of(&r.origin, &r.variant).map(Pair::fact);
                let statement = match role {
                    _ if m.marks.iter().any(|r| read(r) == Some(Fact::Statement)) => None,
                    Role::Provider => Some(Pair::ChannelCallTable),
                    Role::Consumer => Some(Pair::ChannelReceiveTable),
                    _ => None,
                };
                let call = code
                    .files()
                    .get(m.path.as_str())
                    .and_then(|f| f.calls.get(m.call));
                let callee = call.map_or("", |c| c.callee.as_str());
                let marks = (statement.map(|p| p.read(callee, "")).into_iter())
                    .chain(m.marks.iter().cloned())
                    .collect();
                Found {
                    identity: None,
                    role,
                    site,
                    contract,
                    via,
                    method,
                    fragments: Vec::new(),
                    shape: None,
                    lead: None,
                    client: m.client.clone(),
                    marks,
                    // A consumer's site is its handler: the subscribe call registers it.
                    registered: (role == Role::Consumer).then(|| (m.path.clone(), m.call)),
                }
            })
            .chain(ts::aws(code))
            .chain(python::aws(code))
            .collect();
        found.extend(aws::extract(code, Some(indexed)));
        found.extend(crate::contract::gcp::sdk::extract(code, true));
        found.extend(crate::contract::azure::sdk::extract(code, true));
        found
    }

    fn declare(&self, _repo: &Repository, export: &mut Export) {
        for doc in &export.documents {
            for side in &doc.summary.channels {
                let contract = side.contract();
                let merged = match side.role {
                    document::Role::Producer => merge(
                        (export.providers.iter_mut())
                            .filter(|p| p.contract == contract)
                            .map(|p| &mut p.shape),
                        &side.shape,
                    ),
                    document::Role::Consumer => merge(
                        (export.consumers.iter_mut())
                            .filter(|c| c.contract.as_ref() == Some(&contract))
                            .map(|c| &mut c.shape),
                        &side.shape,
                    ),
                };
                if merged {
                    continue;
                }
                let site = format!("{}::{}::{}", export.repository, doc.path, side.label());
                let shape = side.shape.clone();
                let marks = vec![Pair::AsyncapiChannelLiteral.read(side.label(), &site)];
                match side.role {
                    document::Role::Producer => export.providers.push(Provider {
                        contract,
                        site,
                        shape,
                        marks,
                        ..Provider::default()
                    }),
                    document::Role::Consumer => export.consumers.push(Consumer {
                        identity: None,
                        contract: Some(contract),
                        site,
                        via: None,
                        shape,
                        method: None,
                        fragments: Vec::new(),
                        hops: Vec::new(),
                        root: None,
                        lead: None,
                        client: None,
                        marks,
                    }),
                }
            }
        }
        for node in &export.iac {
            let Some(binding) = node.provisioned.as_ref().and_then(|p| p.binding.as_ref()) else {
                continue;
            };
            let mut side = Binding::default();
            side.contract = binding.contract.clone();
            side.exchange = binding.exchange.clone();
            side.pattern = binding.pattern.clone();
            side.site = node.identity(&export.repository);
            if !export.bindings.contains(&side) {
                export.bindings.push(side);
            }
        }
        index::sort_providers(&mut export.providers);
        index::sort_consumers(&mut export.consumers);
    }

    fn provision_uses(&self, exports: &[Export]) -> Vec<(usize, crate::contract::ProvisionUse)> {
        if !exports
            .iter()
            .flat_map(|e| &e.provisioners)
            .any(|p| p.contract.starts_with("channel::amqp::"))
        {
            return Vec::new();
        }
        let routes = Routes::new(exports);
        let mut uses = Vec::new();
        for (n, export) in exports.iter().enumerate() {
            for publish in &export.publishes {
                for (contract, (level, reason)) in routes.reached(publish) {
                    uses.push((
                        n,
                        crate::contract::ProvisionUse {
                            site: publish.site.clone(),
                            contract: contract.into(),
                            level,
                            reason,
                        },
                    ));
                }
            }
        }
        uses
    }

    fn at_call(&self, exports: &[Export], export: &Export, call: &str) -> Vec<String> {
        let mut lines: Vec<_> = export
            .providers
            .iter()
            .filter(|p| p.site == call && p.contract.starts_with(PREFIX))
            .filter_map(|p| p.via.as_deref())
            .filter_map(|via| {
                via.strip_prefix("env:")
                    .map(|name| format!("unresolved environment {name}"))
            })
            .collect();
        let publishes: Vec<_> = export.publishes.iter().filter(|q| q.site == call).collect();
        if publishes.is_empty() {
            return lines;
        }
        let routes = Routes::new(exports);
        for publish in publishes {
            lines.push(format!("publishes {} {}", publish.exchange, publish.key));
            for (queue, (level, reason)) in routes.reached(publish) {
                lines.push(format!("produces {queue} [{}: {reason}]", level.name()));
            }
        }
        lines
    }

    fn link(
        &self,
        consumer: &Consumer,
        _from: &Repository,
        providers: &[(&Repository, &Provider)],
        exports: &[Export],
    ) -> Vec<Link> {
        let Some(contract) = &consumer.contract else {
            return Vec::new();
        };
        let providers = providers.iter().map(|&(_, p)| p);
        let bound = meada_core::marks::level(&consumer.marks);
        (reaching(contract, providers, &Routes::new(exports)).into_iter())
            .map(|(provider, found)| {
                let ends = Ends {
                    provider: found.provider,
                    consumer: bound,
                };
                let mut link = Link::read(
                    consumer.site.clone(),
                    provider.to_string(),
                    contract.clone(),
                    found.marks,
                    ends,
                    found.reason,
                );
                crate::contract::environment_link(&mut link, consumer.via.as_deref());
                link
            })
            .collect()
    }

    fn link_candidate(&self, provider: &Provider, link: &Link, exports: &[Export]) -> bool {
        // The linker's own rule: a name that fits, or a subscription that joins the two names.
        provider.site == link.provider
            && (fits(&provider.contract, &link.contract, "").is_some()
                || subscribed(&provider.contract, &link.contract, &Routes::new(exports)).is_some())
    }

    fn starts<'a>(&self, from: &str, providers: &[(&'a str, &'a str)]) -> Vec<&'a str> {
        if !matches!(
            parse(from),
            Some(("sns" | "eventbridge" | "kinesis", Some(_)))
        ) {
            return Vec::new();
        }
        providers
            .iter()
            .filter(|(contract, _)| *contract == from)
            .map(|(_, site)| *site)
            .collect()
    }

    fn entry(&self, role: Role, contract: &str) -> Option<EntryKind> {
        (role == Role::Consumer && parse(contract).is_some()).then_some(EntryKind::Channel)
    }
}

fn merge<'a>(own: impl Iterator<Item = &'a mut Option<Shape>>, shape: &Option<Shape>) -> bool {
    let mut any = false;
    for own in own {
        any = true;
        if own.is_none() {
            own.clone_from(shape);
        }
    }
    any
}

/// How a consumer's name meets a provider's: the mark of the form, and the reason.
type Met = (Reading, String);

fn fits(produced: &str, consumed: &str, at: &str) -> Option<Met> {
    let (Some((broker, Some(name))), Some((kind, Some(pattern)))) =
        (parse(produced), parse(consumed))
    else {
        return None;
    };
    if produced == consumed {
        return Some((Pair::NameEqual.read(consumed, at), consumed.to_string()));
    }
    let reason = || format!("{produced} wildcard {pattern}");
    (kind == broker && wildcard(broker, pattern, name))
        .then(|| (Pair::NameWildcard.read(pattern, at), reason()))
}

fn routed(publish: &Publish, binding: &Binding) -> Option<Met> {
    if publish.exchange != binding.exchange || !pattern_matches(&binding.pattern, &publish.key) {
        return None;
    }
    let pair = match binding.pattern == publish.key {
        true => Pair::AmqpBindingEqual,
        false => Pair::AmqpBindingPattern,
    };
    let (exchange, pattern) = (&binding.exchange, &binding.pattern);
    Some((
        pair.read(format!("{exchange} {pattern}"), &binding.site),
        format!("{} binding {exchange} {pattern}", binding.contract),
    ))
}

/// The level a match alone gives, as a related side shows it.
fn shown((mark, reason): Met) -> (Level, String) {
    let level = meada_core::marks::level(std::slice::from_ref(&mark));
    (level.unwrap_or(Level::Exact), reason)
}

/// A provider a consumer reaches, with the level the link takes before the consumer's bound:
/// candidates for one provider are ranked by it.
struct Candidate {
    level: Level,
    reason: String,
    marks: Vec<Reading>,
    provider: Option<Level>,
}

impl Candidate {
    fn new((mark, reason): Met, provider: Option<Level>) -> Self {
        let ends = Ends {
            provider,
            consumer: None,
        };
        let level = meada_core::marks::link_level(std::slice::from_ref(&mark), ends);
        Self {
            level,
            reason,
            marks: vec![mark],
            provider,
        }
    }
}

fn reaching<'p>(
    contract: &str,
    providers: impl IntoIterator<Item = &'p Provider>,
    routes: &Routes<'p>,
) -> BTreeMap<&'p str, Candidate> {
    let mut found = BTreeMap::new();
    for p in providers {
        let side = |(mark, mut reason): Met| {
            if let Some(evidence) = crate::contract::environment_reason(p.via.as_deref()) {
                reason += &format!("; {evidence}");
            }
            Candidate::new((mark, reason), meada_core::marks::level(&p.marks))
        };
        let mut own = fits(&p.contract, contract, &p.site).map(side);
        if let Some((matched, others)) = subscribed(&p.contract, contract, routes) {
            let mut candidate = side(matched);
            candidate.marks.extend(others);
            own = Some(join(own, candidate));
        }
        if let Some(own) = own {
            strongest(&mut found, &p.site, own);
        }
    }
    let bindings: Vec<_> = (routes.bindings.iter())
        .filter(|b| b.contract == contract)
        .collect();
    for p in routes.publishes.iter().copied() {
        // A publish is no record: it puts no bound.
        let own = (bindings.iter()).filter_map(|b| routed(p, b));
        if let Some(own) = own
            .map(|m| Candidate::new(m, None))
            .reduce(|a, b| join(Some(a), b))
        {
            strongest(&mut found, &p.site, own);
        }
    }
    found
}

/// The strongest subscription that joins the two names, and the marks of the others: several
/// subscriptions are several matches of one provider, so the link holds every mark.
fn subscribed(source: &str, target: &str, routes: &Routes<'_>) -> Option<(Met, Vec<Reading>)> {
    let mut found: Vec<_> = routes
        .subscriptions
        .iter()
        .filter(|s| s.source == source && s.target == target)
        .map(|s| {
            let pair = match (s.inferred, s.filtered) {
                (false, _) => Pair::SubscriptionLiteral,
                (true, true) => Pair::SubscriptionFiltered,
                (true, false) => Pair::SubscriptionOverridable,
            };
            (
                pair.level(),
                pair.read(&s.target, &s.node),
                s.reason.clone(),
            )
        })
        .collect();
    let at = (0..found.len()).min_by(|&a, &b| {
        let (a, b) = (&found[a], &found[b]);
        (a.0, &a.2).cmp(&(b.0, &b.2))
    })?;
    let (_, mark, reason) = found.swap_remove(at);
    Some((
        (mark, reason),
        found.into_iter().map(|(_, m, _)| m).collect(),
    ))
}

fn rank(c: &Candidate) -> (Level, &str) {
    (c.level, &c.reason)
}

/// Two matches of one provider record are two marks of one link, for the same fact (form): the
/// stronger keeps its level and reason, and the link holds both marks. One record puts one bound
/// on both, so the joined marks give the level of the stronger.
fn join(known: Option<Candidate>, mut matched: Candidate) -> Candidate {
    let Some(mut known) = known else {
        return matched;
    };
    if rank(&matched) < rank(&known) {
        matched.marks.append(&mut known.marks);
        matched
    } else {
        known.marks.append(&mut matched.marks);
        known
    }
}

/// Of two provider records at one site, the stronger candidate is kept whole: each has its own
/// bound, so the marks of one would not hold the level of the other.
fn strongest<'k>(found: &mut BTreeMap<&'k str, Candidate>, key: &'k str, matched: Candidate) {
    if found
        .get(key)
        .is_none_or(|known| rank(&matched) < rank(known))
    {
        found.insert(key, matched);
    }
}

fn wildcard(broker: &str, pattern: &str, name: &str) -> bool {
    match broker {
        "nats" => nats(pattern, name),
        _ => false,
    }
}

fn nats(pattern: &str, subject: &str) -> bool {
    if subject.split('.').any(|t| t == "*" || t == ">") {
        return false;
    }
    let mut subject = subject.split('.');
    let mut pattern = pattern.split('.').peekable();
    while let Some(token) = pattern.next() {
        match (token, subject.next()) {
            (">", Some(_)) => return pattern.peek().is_none(),
            ("*", Some(_)) => {}
            (token, Some(t)) if token == t => {}
            _ => return false,
        }
    }
    subject.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::{Channel, nats, pattern_matches};
    use crate::contract::{ContractKind, Role};
    use crate::entry::EntryKind;
    use crate::index::{Binding, Consumer, Export, Provider, Publish};

    fn provider(contract: &str, site: &str) -> Provider {
        Provider {
            contract: contract.into(),
            site: site.into(),
            ..Provider::default()
        }
    }

    fn consumer(contract: &str, site: &str) -> Consumer {
        Consumer {
            identity: None,
            contract: Some(contract.into()),
            site: site.into(),
            via: None,
            shape: None,
            method: None,
            fragments: Vec::new(),
            hops: Vec::new(),
            root: None,
            lead: None,
            client: None,
            marks: Vec::new(),
        }
    }

    fn related(exports: &[Export], contract: &str) -> Vec<String> {
        let sides = Channel.related_sides(exports, &exports[0], contract);
        (sides.into_iter())
            .map(|r| {
                let (site, role, words) = (r.site, r.role.name(), r.words);
                match r.matched {
                    Some((level, reason)) => {
                        format!("{site} {role} {words} [{}: {reason}]", level.name())
                    }
                    None => format!("{site} {role} {words}"),
                }
            })
            .collect()
    }

    fn workspace() -> [Export; 1] {
        let mut binding = Binding::default();
        binding.contract = "channel::rabbitmq::q".into();
        binding.exchange = "ex".into();
        binding.pattern = "order.*".into();
        binding.site = "r::b.ts::bind".into();
        let mut publish = Publish::default();
        publish.exchange = "ex".into();
        publish.key = "order.created".into();
        publish.site = "r::a.ts::pub".into();
        [Export {
            providers: vec![provider(
                "channel::nats::orders.created",
                "r::a.ts::produce",
            )],
            consumers: vec![
                consumer("channel::nats::orders.*", "r::b.ts::watch"),
                consumer("channel::nats::orders.created", "r::b.ts::handle"),
            ],
            bindings: vec![binding],
            publishes: vec![publish],
            ..Export::default()
        }]
    }

    #[test]
    fn two_matches_of_one_provider_are_two_marks_of_one_link() {
        use super::{Level, Pair};
        let equal =
            || super::Candidate::new((Pair::NameEqual.read("q", "r::a"), "equal".into()), None);
        let filtered = || {
            let mark = Pair::SubscriptionFiltered.read("q", "s");
            super::Candidate::new((mark, "filtered".into()), None)
        };
        for order in [[equal(), filtered()], [filtered(), equal()]] {
            let kept = (order.into_iter())
                .fold(None, |known, matched| Some(super::join(known, matched)))
                .unwrap();
            assert_eq!((kept.level, kept.reason.as_str()), (Level::Exact, "equal"));
            let mut pairs: Vec<_> = (kept.marks.iter()).map(|m| m.variant.clone()).collect();
            pairs.sort();
            assert_eq!(pairs, ["equal", "filtered"]);
        }
    }

    #[test]
    fn two_subscriptions_of_one_pair_give_the_strongest_and_the_other_mark() {
        let subscription = |node: &str, filtered: bool| crate::iac::subscription::Subscription {
            source: "channel::sns::alerts".into(),
            node: node.into(),
            root: ".".into(),
            target: "channel::sqs::jobs".into(),
            inferred: filtered,
            filtered,
            reason: node.into(),
        };
        let exports = [Export {
            subscriptions: vec![subscription("b", true), subscription("a", false)],
            ..Export::default()
        }];
        let routes = super::Routes::new(&exports);
        let ((mark, reason), others) =
            super::subscribed("channel::sns::alerts", "channel::sqs::jobs", &routes).unwrap();
        assert_eq!((mark.variant.as_str(), reason.as_str()), ("literal", "a"));
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].variant, "filtered");
    }

    #[test]
    fn two_provider_records_at_one_site_give_the_level_of_the_one_kept() {
        use super::{Level, Pair};
        // One call a workload's environment names twice: the record of the consumer's own name
        // rests on the environment, the other names a topic a filtered subscription joins.
        let mut named = provider("channel::sqs::jobs", "r::a.ts::send");
        named.marks = vec![Pair::WorkloadEnvValue.read("JOBS", "r::chart")];
        let mut topic = provider("channel::sns::alerts", "r::a.ts::send");
        topic.marks = vec![Pair::ChannelCallTable.read("publish", "r::a.ts::send")];
        let exports = [Export {
            subscriptions: vec![crate::iac::subscription::Subscription {
                source: "channel::sns::alerts".into(),
                node: "aws_sns_topic_subscription.jobs".into(),
                root: ".".into(),
                target: "channel::sqs::jobs".into(),
                inferred: true,
                filtered: true,
                reason: "a filtered subscription".into(),
            }],
            ..Export::default()
        }];
        let repo = crate::workspace::Repository {
            identity: "r".into(),
            root: Default::default(),
            config: Default::default(),
            decisions: Default::default(),
            index: Default::default(),
        };
        let consumer = consumer("channel::sqs::jobs", "r::b.ts::handle");
        for providers in [[&named, &topic], [&topic, &named]] {
            let providers = providers.map(|p| (&repo, p));
            let links = Channel.link(&consumer, &repo, &providers, &exports);
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].level, Level::Inferred, "{:?}", links[0].marks);
        }
    }

    #[test]
    fn a_channel_is_reached_through_wildcards_publishes_and_bindings() {
        let exports = workspace();
        let wildcard = "[inferred: channel::nats::orders.created wildcard orders.*]";
        assert_eq!(
            related(&exports, "channel::nats::orders.created"),
            [format!("r::b.ts::watch consumer consumer {wildcard}")]
        );
        assert_eq!(
            related(&exports, "channel::nats::orders.*"),
            [format!("r::a.ts::produce provider producer {wildcard}")]
        );
        let routed = "[inferred: channel::rabbitmq::q binding ex order.*]";
        assert_eq!(
            related(&exports, "channel::rabbitmq::q"),
            [
                format!("r::a.ts::pub provider producer {routed}"),
                "r::b.ts::bind binding binding ex order.*".to_string(),
            ]
        );
        assert!(related(&exports, "channel::kafka::none").is_empty());
    }

    #[test]
    fn a_consumer_of_a_channel_is_an_entry_point_named_or_unresolved_and_a_provider_is_not() {
        for contract in ["channel::kafka::orders.created", "channel::kafka"] {
            assert_eq!(
                Channel.entry(Role::Consumer, contract),
                Some(EntryKind::Channel)
            );
            assert_eq!(Channel.entry(Role::Provider, contract), None);
        }
    }

    #[test]
    fn a_side_with_only_its_broker_prefix_is_unresolved() {
        assert!(crate::contract::unresolved("channel::kafka"));
        assert!(!crate::contract::unresolved(
            "channel::kafka::orders.created"
        ));
    }

    #[test]
    fn a_channel_ranks_against_its_broker_and_its_name() {
        assert_eq!(
            Channel.parts("channel::kafka::orders.created"),
            (Some("kafka"), Some("orders.created"))
        );
        assert_eq!(Channel.parts("channel::kafka"), (Some("kafka"), None));
    }

    #[test]
    fn amqp_patterns_follow_topic_exchange_rules() {
        let table = [
            ("order.created", "order.created", true),
            ("order.created", "order.shipped", false),
            ("order.created", "order", false),
            ("order", "order.created", false),
            ("*.created", "order.created", true),
            ("*.created", "created", false),
            ("*.created", "a.b.created", false),
            ("order.*", "order", false),
            ("order.*.paid", "order.eu.paid", true),
            ("order.*.paid", "order.paid", false),
            ("#", "", true),
            ("#", "order.created.eu", true),
            ("order.#", "order", true),
            ("order.#", "order.created.eu", true),
            ("order.#", "orders.created", false),
            ("#.created", "created", true),
            ("#.created", "a.b.created", true),
            ("#.created", "a.b.shipped", false),
            ("a.#.z", "a.z", true),
            ("a.#.z", "a.b.c.z", true),
            ("a.#.z", "a.b.c", false),
            ("*.#", "a", true),
            ("#.#", "a.b", true),
        ];
        for (pattern, key, matches) in table {
            assert_eq!(pattern_matches(pattern, key), matches, "{pattern} on {key}");
        }
    }

    #[test]
    fn amqp_repeated_hashes_do_not_expand_and_oversized_keys_are_refused() {
        let pattern = format!("{}.missing", vec!["#"; 100].join("."));
        let key = vec!["a"; 100].join(".");
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert!(!pattern_matches(&pattern, &key));
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
        let oversized = "a".repeat(super::AMQP_ROUTING_MAX + 1);
        assert!(!pattern_matches("#", &oversized));
        assert!(!pattern_matches(&oversized, "a"));
        assert!(super::topology_pattern("topic", &oversized).is_none());
        assert!(super::topology_pattern("direct", "order.*").is_none());
        assert_eq!(super::topology_pattern("fanout", "ignored"), Some("#"));
        assert!(super::topology_pattern("headers", "order.created").is_none());
    }

    #[test]
    fn a_publish_at_a_call_adds_the_queues_it_reaches() {
        let exports = workspace();
        assert_eq!(
            Channel.at_call(&exports, &exports[0], "r::a.ts::pub"),
            [
                "publishes ex order.created",
                "produces channel::rabbitmq::q [inferred: channel::rabbitmq::q binding ex order.*]",
            ]
        );
        assert!(
            Channel
                .at_call(&exports, &exports[0], "r::a.ts::other")
                .is_empty()
        );
    }

    #[test]
    fn nats_subjects_match_through_star_and_greater_than() {
        for (pattern, subject, matches) in [
            ("orders.*", "orders.created", true),
            ("orders.*", "orders.eu.created", false),
            ("orders.*", "orders", false),
            ("orders.>", "orders.created", true),
            ("orders.>", "orders.eu.created", true),
            ("orders.>", "orders", false),
            (">", "orders", true),
            (">", "orders.eu.created", true),
            ("*.created", "orders.created", true),
            ("*.created", "orders.eu.created", false),
            ("orders.*.created", "orders.eu.created", true),
            ("orders.*.created", "orders.created", false),
            ("orders.>.created", "orders.eu.created", false),
            ("orders.created", "orders.created", true),
            ("orders.created", "orders.created.late", false),
            ("orders.created.late", "orders.created", false),
            ("orders.*", "orders.>", false),
            (">", "orders.*", false),
        ] {
            assert_eq!(
                nats(pattern, subject),
                matches,
                "{pattern} against {subject}"
            );
        }
    }

    #[test]
    fn an_inline_handler_is_named_after_its_channels_in_the_order_found() {
        use crate::contract::Site;
        use crate::index::Indexed;
        use crate::lang::{LanguagePack, ts::TsJs};
        use crate::resolve::{Code, Resolver};
        use std::collections::BTreeMap;

        let src = r#"import { Kafka } from "kafkajs";
const kafka = new Kafka({ brokers: ["k:9092"] });
const consumer = kafka.consumer({ groupId: "g" });
export async function listen() {
  await consumer.subscribe({ topics: ["orders.created", "billing.invoices"] });
  await consumer.run({ eachMessage: async () => {} });
}
"#;
        let facts = TsJs.parse("a.ts", src.as_bytes()).unwrap();
        let files = BTreeMap::from([("a.ts", &facts)]);
        let modules = TsJs.modules(&[], &BTreeMap::new()).unwrap();
        let resolver = Resolver::new(&files, modules, &TsJs);
        let code = Code::new(&resolver, &files, &TsJs);
        let indexed = Indexed {
            manifests: &[],
            tsconfigs: &[],
            exported: &[],
            files: &["a.ts"],
            configs: &[],
            symlinks: &[],
            channel_clients: &[],
        };
        let sites: Vec<_> = Channel
            .extract(&code, &indexed)
            .into_iter()
            .map(|f| match f.site {
                Site::Inline { name, .. } => name,
                _ => panic!("a consumer of an inline handler"),
            })
            .collect();
        assert_eq!(
            sites, ["kafka orders.created billing.invoices"; 2],
            "one site per topic, both named alike"
        );
    }
}
