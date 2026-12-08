//! The marks of an item and the one function that gives its level. `Pair` is the closed list of
//! origin and variant pairs: each value has its fact and its level in one row of `pairs!`, so a
//! pair with no row does not exist, and a reader writes a mark through `Pair::read` alone.

use std::collections::BTreeMap;

use crate::export::{Level, Reading};

/// What a mark speaks to. The level of an item is the strongest mark of each fact, then the
/// weakest of those. `Unknown` stands for the fact of a pair this list does not hold: each
/// unknown origin is a fact of its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Fact {
    Statement,
    Handler,
    Value,
    Target,
    Form,
    Hop,
    Choice,
    Unknown,
}

macro_rules! pairs {
    ($($pair:ident = $origin:literal $variant:literal $fact:ident $level:ident,)*) => {
        /// One pair of origin and variant, the four answers of each in its row.
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub enum Pair {
            $($pair,)*
        }

        impl Pair {
            /// Every pair, in the order of the rows.
            pub const ALL: &'static [Pair] = &[$(Pair::$pair,)*];

            pub fn origin(self) -> &'static str {
                match self {
                    $(Pair::$pair => $origin,)*
                }
            }

            pub fn variant(self) -> &'static str {
                match self {
                    $(Pair::$pair => $variant,)*
                }
            }

            pub fn fact(self) -> Fact {
                match self {
                    $(Pair::$pair => Fact::$fact,)*
                }
            }

            pub fn level(self) -> Level {
                match self {
                    $(Pair::$pair => Level::$level,)*
                }
            }
        }
    };
}

pairs! {
    // On a provider.
    RouteTable = "route" "table" Statement Exact,
    OpenapiOperationLiteral = "openapi-operation" "literal" Statement Exact,
    IacRouteLiteral = "iac-route" "literal" Statement Exact,
    IacRouteOverridable = "iac-route" "overridable" Value Inferred,
    HandlerAbsent = "handler" "absent" Handler Inferred,
    ChannelCallTable = "channel-call" "table" Statement Exact,
    AsyncapiChannelLiteral = "asyncapi-channel" "literal" Statement Exact,
    SdkCallTable = "sdk-call" "table" Statement Exact,
    ResourceDeclarationLiteral = "resource-declaration" "literal" Statement Declared,
    AppConfigLiteral = "app-config" "literal" Value Exact,
    AppConfigPartial = "app-config" "partial" Value Inferred,
    AppConfigSeveral = "app-config" "several" Value Inferred,
    WorkloadEnvAgreed = "workload-env" "agreed" Value Declared,
    WorkloadEnvValue = "workload-env" "value" Value Inferred,
    WorkloadEnvDecidedImage = "workload-env" "decided-image" Value Decided,
    WorkloadEnvSuggestedImage = "workload-env" "suggested-image" Value Suggested,
    CiBuildLiteral = "ci-build" "literal" Statement Exact,
    CiBuildTemplatePattern = "ci-build" "template-pattern" Statement Declared,
    CiBuildPattern = "ci-build" "pattern" Statement Inferred,
    PushCommandLiteral = "push-command" "literal" Statement Exact,
    PushCommandPattern = "push-command" "pattern" Statement Inferred,
    ComposeBuildLiteral = "compose-build" "literal" Statement Exact,
    ComposeBuildOverridable = "compose-build" "overridable" Statement Inferred,
    ComposeBuildPattern = "compose-build" "pattern" Statement Inferred,
    ManifestPackageLiteral = "manifest-package" "literal" Statement Exact,
    AlertRuleLiteral = "alert-rule" "literal" Statement Exact,
    CiCallableLiteral = "ci-callable" "literal" Statement Exact,
    // On a consumer.
    CallTable = "call" "table" Statement Exact,
    ChannelReceiveTable = "channel-receive" "table" Statement Exact,
    HelmValueDeclared = "helm-value" "declared" Statement Declared,
    HelmValueUndeclared = "helm-value" "undeclared" Statement Inferred,
    HelmValuePattern = "helm-value" "pattern" Statement Inferred,
    WorkloadImageLiteral = "workload-image" "literal" Statement Exact,
    WorkloadImageThroughValue = "workload-image" "through-value" Statement Inferred,
    WorkloadImagePattern = "workload-image" "pattern" Statement Inferred,
    ManifestDependencyLiteral = "manifest-dependency" "literal" Statement Exact,
    ScriptCommandTable = "script-command" "table" Statement Exact,
    ScriptInstallLiteral = "script-install" "literal" Statement Exact,
    ImportStatementLiteral = "import-statement" "literal" Statement Exact,
    AlertRouteLiteral = "alert-route" "literal" Statement Exact,
    CiUsesLiteral = "ci-uses" "literal" Statement Exact,
    // On a link.
    HostLiteral = "host" "literal" Target Exact,
    ChartPairTable = "chart-pair" "table" Target Declared,
    BaseUrlLiteral = "base-url" "literal" Target Declared,
    PeerEnvLiteral = "peer-env" "literal" Target Inferred,
    MatchPathOnly = "match" "path-only" Target Inferred,
    KubeServiceLiteral = "kube-service" "literal" Target Inferred,
    ComposeServiceLiteral = "compose-service" "literal" Target Inferred,
    IngressLiteral = "ingress" "literal" Target Inferred,
    DecisionPerson = "decision" "person" Target Decided,
    DecisionModel = "decision" "model" Target Suggested,
    NameEqual = "name" "equal" Form Exact,
    NameWildcard = "name" "wildcard" Form Inferred,
    NamePattern = "name" "pattern" Form Exact,
    ServeGatewayLiteral = "serve-gateway" "literal" Form Inferred,
    OpenapiServerLiteral = "openapi-server" "literal" Form Inferred,
    IngressPathLiteral = "ingress-path" "literal" Form Inferred,
    AmqpBindingEqual = "amqp-binding" "equal" Form Exact,
    AmqpBindingPattern = "amqp-binding" "pattern" Form Inferred,
    SubscriptionLiteral = "subscription" "literal" Form Exact,
    SubscriptionFiltered = "subscription" "filtered" Form Inferred,
    SubscriptionOverridable = "subscription" "overridable" Form Inferred,
    AlertMatcherEqual = "alert-matcher" "equal" Form Exact,
    AlertMatcherOther = "alert-matcher" "other" Form Inferred,
    AlertmanagerConfigNamespaced = "alertmanager-config" "namespaced" Target Inferred,
    DependencyPattern = "dependency" "pattern" Form Inferred,
    DependencyUnsourced = "dependency" "unsourced" Form Inferred,
    DependencyByName = "dependency" "by-name" Form Inferred,
    ImportResolved = "import" "resolved" Hop Exact,
    ImportUncertain = "import" "uncertain" Hop Inferred,
    ConsoleScriptByPackage = "console-script" "by-package" Hop Exact,
    ConsoleScriptInstalled = "console-script" "installed" Hop Exact,
    ConsoleScriptNotInstalled = "console-script" "not-installed" Hop Inferred,
    WorkloadEnvCompleted = "workload-env" "completed" Value Inferred,
    RunnerNamesSeveral = "runner-names" "several" Choice Inferred,
}

impl Pair {
    /// The pair `origin` and `variant` name, `None` for one this list does not hold.
    pub fn of(origin: &str, variant: &str) -> Option<Pair> {
        (Pair::ALL.iter().copied()).find(|p| p.origin() == origin && p.variant() == variant)
    }

    /// The mark of this pair: `detail` says what exactly, `at` where a person opens to check it.
    pub fn read(self, detail: impl Into<String>, at: impl Into<String>) -> Reading {
        Reading {
            origin: self.origin().to_string(),
            variant: self.variant().to_string(),
            detail: detail.into(),
            at: at.into(),
        }
    }
}

/// The level a list of marks gives: the strongest mark of each fact, then the weakest of those.
/// A pair `Pair::of` does not know reads `inferred`, in a fact of its own for its origin.
/// `None` for an empty list.
pub fn level(marks: &[Reading]) -> Option<Level> {
    let mut facts: BTreeMap<(Fact, &str), Level> = BTreeMap::new();
    for mark in marks {
        let (fact, level) = match Pair::of(&mark.origin, &mark.variant) {
            Some(pair) => ((pair.fact(), ""), pair.level()),
            None => ((Fact::Unknown, mark.origin.as_str()), Level::Inferred),
        };
        let strongest = facts.entry(fact).or_insert(level);
        *strongest = (*strongest).min(level);
    }
    facts.into_values().max()
}

/// The levels of a link's two ends. An end with no level, or that is no record, is `None` and
/// puts no bound.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ends {
    pub provider: Option<Level>,
    pub consumer: Option<Level>,
}

/// Who a saved decision is from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chosen {
    Person,
    Model,
}

/// Who chose the item `marks` are of: a person when one mark is a person's decision, else a model
/// when one is a model's, else nobody.
pub fn chosen(marks: &[Reading]) -> Option<Chosen> {
    let has = |pair| pairs(marks).any(|p| p == pair);
    if has(Pair::DecisionPerson) {
        return Some(Chosen::Person);
    }
    has(Pair::DecisionModel).then_some(Chosen::Model)
}

/// The level of a link: the weakest of its own marks' level and its two ends', `exact` when none
/// puts a bound. A saved decision's mark changes that:
///
/// * a model's, with no person's, reads `suggested` whatever else the link carries: the count
///   found two or more candidates, and a model's choice does not settle it;
/// * a person's is a floor: the link reads the stronger of `decided` and what its other marks and
///   its ends give;
/// * a person's with no other mark reads `decided`: the ends give it no strength, since nothing
///   but the decision says the call reaches that provider.
///
/// The count is not here: the linker that counts sets `ambiguous` itself.
pub fn link_level(own: &[Reading], ends: Ends) -> Level {
    let others: Vec<Reading> = (own.iter())
        .filter(|m| chosen(std::slice::from_ref(*m)).is_none())
        .cloned()
        .collect();
    let given = [level(&others), ends.provider, ends.consumer]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(Level::Exact);
    match chosen(own) {
        None => given,
        Some(Chosen::Model) => Level::Suggested,
        Some(Chosen::Person) if others.is_empty() => Level::Decided,
        Some(Chosen::Person) => given.min(Level::Decided),
    }
}

/// The pairs of `marks` this list knows, in their order.
pub fn pairs(marks: &[Reading]) -> impl Iterator<Item = Pair> + '_ {
    (marks.iter()).filter_map(|m| Pair::of(&m.origin, &m.variant))
}

/// Sorts `marks` in the order they are written and keeps each equal mark once.
pub fn settle(marks: &mut Vec<Reading>) {
    marks.sort();
    marks.dedup();
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_pair_has_a_unique_name_that_parses_back() {
        let mut names = HashSet::new();
        for &pair in Pair::ALL {
            assert!(
                names.insert((pair.origin(), pair.variant())),
                "{pair:?} twice"
            );
            assert_eq!(Pair::of(pair.origin(), pair.variant()), Some(pair));
        }
    }

    #[test]
    fn an_unknown_pair_reads_inferred_in_a_fact_of_its_own() {
        let unknown = |origin: &str| Reading {
            origin: origin.into(),
            variant: "new".into(),
            detail: String::new(),
            at: String::new(),
        };
        assert_eq!(level(&[unknown("structure")]), Some(Level::Inferred));
        // Its own fact: a stronger `statement` mark does not lift it.
        let route = Pair::RouteTable.read("express", "a.ts:1");
        assert_eq!(
            level(&[route.clone(), unknown("structure")]),
            Some(Level::Inferred)
        );
        // `decided` is stronger than the unknown's `inferred`, which bounds it.
        let decided = Pair::WorkloadEnvDecidedImage.read("", "");
        assert_eq!(
            level(&[decided, unknown("structure")]),
            Some(Level::Inferred)
        );
        // Nor does it lift a weaker known mark of another fact.
        let model = Pair::DecisionModel.read("", "");
        assert_eq!(
            level(&[model, unknown("structure")]),
            Some(Level::Suggested)
        );
        // Two unknown origins are two facts; two marks of one unknown origin are one.
        assert_eq!(
            level(&[route, unknown("a"), unknown("b")]),
            Some(Level::Inferred)
        );
        assert_eq!(level(&[]), None);
    }

    #[test]
    fn the_strongest_of_each_fact_then_the_weakest_of_those() {
        let marks = [
            Pair::RouteTable.read("express", "a.ts:1"),
            Pair::IacRouteOverridable.read("", "a.yaml#x"),
            Pair::AppConfigLiteral.read("", "app.yaml#base"),
        ];
        // `value`: exact beats inferred; `statement`: exact. The weakest of those is exact.
        assert_eq!(level(&marks), Some(Level::Exact));
        let marks = [
            Pair::RouteTable.read("express", "a.ts:1"),
            Pair::HandlerAbsent.read("", "a.ts:1"),
        ];
        assert_eq!(level(&marks), Some(Level::Inferred));
    }

    #[test]
    fn the_same_marks_in_any_order_give_the_same_level() {
        let marks = [
            Pair::ResourceDeclarationLiteral.read("", "meada.toml#a"),
            Pair::WorkloadEnvValue.read("", "values.yaml#env"),
            Pair::SdkCallTable.read("aws", "a.ts:3"),
            Pair::WorkloadEnvAgreed.read("", "values.yaml#env"),
        ];
        let want = level(&marks);
        assert_eq!(want, Some(Level::Declared));
        let mut reversed = marks.to_vec();
        reversed.reverse();
        assert_eq!(level(&reversed), want);
        let mut sorted = marks.to_vec();
        settle(&mut sorted);
        assert_eq!(level(&sorted), want);
    }

    #[test]
    fn a_gateway_client_reads_inferred() {
        let own = [
            Pair::HostLiteral.read("billing.example.com", "r::a.ts::f::fetch#0"),
            Pair::ServeGatewayLiteral.read("/api", "meada.toml#serve"),
        ];
        assert_eq!(link_level(&own, Ends::default()), Level::Inferred);
    }

    #[test]
    fn a_link_takes_the_weakest_of_its_marks_and_its_ends() {
        let own = [Pair::HostLiteral.read("", ""), Pair::NameEqual.read("", "")];
        let ends = Ends {
            provider: Some(Level::Exact),
            consumer: Some(Level::Declared),
        };
        assert_eq!(link_level(&own, ends), Level::Declared);
        let ends = Ends {
            provider: None,
            consumer: None,
        };
        assert_eq!(link_level(&own, ends), Level::Exact);
        assert_eq!(link_level(&[], ends), Level::Exact);
    }

    fn link(marks: Vec<Reading>, ends: Ends) -> crate::export::Link {
        crate::export::Link::read("c".into(), "p".into(), "k".into(), marks, ends, "r".into())
    }

    #[test]
    fn add_never_strengthens_a_link() {
        let consumer = Some(Level::Inferred);
        let ends = Ends {
            consumer,
            ..Ends::default()
        };
        let mut held = link(vec![Pair::HostLiteral.read("h", "c")], ends);
        assert_eq!(held.level, Level::Inferred);
        held.add(Pair::NameEqual.read("k", "c"));
        assert_eq!(
            held.level,
            Level::Inferred,
            "an exact mark does not lift an end's bound"
        );
        let mut lowered = link(vec![Pair::HostLiteral.read("h", "c")], Ends::default());
        lowered.add(Pair::WorkloadEnvCompleted.read("BASE", "c"));
        assert_eq!(lowered.level, Level::Inferred);
        assert_eq!(lowered.marks.len(), 2);
    }

    #[test]
    fn a_contested_link_stays_ambiguous_after_add() {
        let mut contested = link(vec![Pair::HostLiteral.read("h", "c")], Ends::default());
        contested.contest();
        contested.add(Pair::NameEqual.read("k", "c"));
        assert_eq!(contested.level, Level::Ambiguous);
    }

    #[test]
    fn settle_sorts_by_origin_variant_at_and_detail_and_keeps_one_of_each() {
        let mut marks = vec![
            Pair::RouteTable.read("b", "x:2"),
            Pair::RouteTable.read("a", "x:2"),
            Pair::CallTable.read("fetch", "z"),
            Pair::RouteTable.read("z", "x:1"),
            Pair::RouteTable.read("a", "x:2"),
        ];
        settle(&mut marks);
        let got: Vec<_> = (marks.iter())
            .map(|m| (m.origin.as_str(), m.at.as_str(), m.detail.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("call", "z", "fetch"),
                ("route", "x:1", "z"),
                ("route", "x:2", "a"),
                ("route", "x:2", "b")
            ]
        );
    }
}
