// The base is a key of the application's configuration, read in the function that calls.
import type { Config } from './config.ts';

export async function cfgPing(config: Config): Promise<void> {
  const base = config.getString('app.cfgkey.baseUrl');
  await fetch(`${base}/cfgkey/ping`, { method: 'GET' });
}
