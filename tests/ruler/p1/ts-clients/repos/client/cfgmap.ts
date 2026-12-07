// As envmap, each base a key of the application's configuration with its trailing slashes taken off.
import type { Config } from './config.ts';

type EnvName = 'sandbox' | 'staging' | 'production';

interface PerEnv {
  endpoint: string;
  token: string;
}

export class CfgMap {
  private readonly perEnv: Record<EnvName, PerEnv>;
  private readonly opts: { config: Config };

  constructor(opts: { config: Config }) {
    this.opts = opts;
    const envs = opts.config.getConfig('app.cfgmap.environments');
    this.perEnv = {
      sandbox: {
        endpoint: envs.getString('sandbox.endpoint').replace(/\/+$/, ''),
        token: envs.getString('sandbox.token'),
      },
      staging: {
        endpoint: envs.getString('staging.endpoint').replace(/\/+$/, ''),
        token: envs.getString('staging.token'),
      },
      production: {
        endpoint: envs.getString('production.endpoint').replace(/\/+$/, ''),
        token: envs.getString('production.token'),
      },
    };
  }

  async getFlag(env: EnvName, ns: string, key: string): Promise<unknown> {
    return this.request<unknown>(env, 'GET', `/cfgmap/api/v1/namespaces/${ns}/flags/${key}`);
  }

  private async request<T>(env: EnvName, method: 'GET' | 'POST', path: string): Promise<T> {
    const cfg = this.perEnv[env];
    const url = `${cfg.endpoint}${path}`;
    const response = await fetch(url, { method });
    return (await response.json()) as T;
  }
}
