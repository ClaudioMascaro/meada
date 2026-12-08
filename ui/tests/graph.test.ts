// @vitest-environment node
import { readFileSync } from 'node:fs';
import { beforeAll, expect, test } from 'vitest';
import { initSync, init } from '../wasm/meada_core';
import { graphModel } from '../src/graph';

beforeAll(() => {
  initSync({ module: readFileSync('wasm/meada_core_bg.wasm') });
  init('en');
});
const golden = (name: string) => readFileSync(`../tests/golden/${name}.export.json`, 'utf8');

test('communities retain the chain golden members', () => {
  const graph = graphModel(golden('chain-web'));
  expect(graph.communities).toHaveLength(3);
  expect(graph.communities[0]).toEqual({
    name: 'src', members: [
      'example.com/chain/web::src/api/client.ts::BASE',
      'example.com/chain/web::src/api/client.ts::request',
      'example.com/chain/web::src/dashboard.ts::cancel',
      'example.com/chain/web::src/orders.ts::cancelOrder',
    ],
  });
});

test('contracts group each concrete contract with its provider and consumer sites', () => {
  const graph = graphModel(golden('chain-catalog'));
  expect(graph.contracts).toContainEqual({
    contract: 'http::GET::/api/products/{}',
    providers: ['example.com/chain/catalog::app/api/products/[id]/route.ts::GET'],
    consumers: [],
  });
  expect(graph.contracts).toContainEqual({
    contract: 'resource::postgres::orders', providers: [], consumers: ['example.com/chain/catalog'],
  });
});

test('links include only cross-repository consumers and providers with their levels', () => {
  const graph = graphModel(golden('chain-web'));
  expect(graph.links).toHaveLength(5);
  expect(graph.links[0]).toMatchObject({
    consumer: 'example.com/chain/web::src/dashboard.ts::cancel::cancelOrder#0',
    provider: 'example.com/chain/gateway::src/orders.ts::cancelOrder', level: 'inferred',
  });
});

test('a link whose sites belong to the same repository is excluded from cross-repository links', () => {
  const data = JSON.parse(golden('chain-web'));
  data.links.push({
    consumer: 'example.com/chain/web::local.ts::caller', provider: 'example.com/chain/web::local.ts::provider',
    contract: 'http::GET::/local', level: 'exact', reason: 'same repository',
  });
  expect(graphModel(JSON.stringify(data)).links).toHaveLength(5);
});

test('shape drift retains missing paths with their levels and unchecked paths with their open part', () => {
  const graph = graphModel(golden('chain-drift-catalog'));
  expect(graph.drift).toContainEqual(expect.objectContaining({
    consumer: 'example.com/chain/web::src/comments.ts::comments::fetch#0',
    missing: { '[].rating': 'inferred' }, unchecked: { '[].meta.stars': '[].meta' },
  }));
});

test('decisions retain the decider and probability, and stale decisions retain their cause', () => {
  const graph = graphModel(golden('chain-web.decided'));
  expect(graph.decisions).toHaveLength(2);
  expect(graph.decisions).toContainEqual(expect.objectContaining({ by: 'human', level: 'decided' }));
  expect(graph.decisions).toContainEqual(expect.objectContaining({ by: 'openrouter/jev', p: 0.62, level: 'suggested' }));
  const stale = graphModel(golden('chain-web.stale-call-gone')).stale;
  expect(stale).toContainEqual({
    call: 'example.com/chain/web::src/status.ts::health::fetch#0',
    target: 'example.com/chain/gateway::http::GET::/api/health', cause: 'call-gone',
  });
});

test('a documentary decision survives the WASM round trip in both views', () => {
  const data = JSON.parse(golden('chain-web.decided'));
  const operation = 'example.com/chain/catalog::openapi.yaml::POST /api/events';
  const pick = data.links.find((link: { by?: string }) => link.by === 'openrouter/jev');
  pick.provider = operation;
  pick.document = operation;
  const graph = graphModel(JSON.stringify(data));
  for (const rows of [graph.links, graph.decisions]) {
    expect(rows).toContainEqual(expect.objectContaining({ document: operation, provider: operation, by: 'openrouter/jev', p: 0.62 }));
  }
});

test('an invalid export is refused with the core parse error before building any view', () => {
  expect(() => graphModel('{"repository":"x","files":[{"path":"a","hash":7}]}'))
    .toThrow('files[0].hash');
});

test('config use sites stay separate from directed sides, even without a provisioner', () => {
  const data = JSON.parse(golden('chain-web'));
  data.uses = [{ contract: 'channel::sqs::configured',
    site: 'example.com/chain/web', at: 'values.yaml#queue' }];
  const graph = graphModel(JSON.stringify(data));
  expect(graph.contracts.find(row => row.contract === 'channel::sqs::configured')).toEqual({
    contract: 'channel::sqs::configured', providers: [], consumers: [],
    uses: ['example.com/chain/web values.yaml#queue'],
  });
});

test('image builders retain their config locations and direct workloads retain their code paths', () => {
  const data = JSON.parse(golden('chain-web'));
  const step = `${data.repository}::.github/workflows/build.yml::jobs.publish.steps[0]`;
  data.providers = [{ contract: 'image::ghcr.io/acme/orders', site: step, at: '.github/workflows/build.yml#jobs.publish.steps[0].with.tags' }];
  data.consumers = [];
  data.links = [];
  data.executions = [{ workload: `${data.repository}::compose.yaml::services.orders`, root: '.', repository: data.repository, path: 'src', level: 'exact', reason: 'Compose build compose.yaml#services.orders.build' }];
  const graph = graphModel(JSON.stringify(data));
  expect(graph.contracts).toEqual([{ contract: 'image::ghcr.io/acme/orders', providers: [`${step} (.github/workflows/build.yml#jobs.publish.steps[0].with.tags)`], consumers: [] }]);
  expect(graph.executions).toEqual(data.executions);
});
