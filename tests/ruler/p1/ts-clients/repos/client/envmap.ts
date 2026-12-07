// Three bases, one per environment, each an environment variable, and a helper that picks one by
// an argument.
type EnvName = 'sandbox' | 'staging' | 'production';

interface PerEnv {
  endpoint: string | undefined;
}

export class EnvMap {
  private readonly perEnv: Record<EnvName, PerEnv>;

  constructor() {
    this.perEnv = {
      sandbox: { endpoint: process.env.ENVMAP_SANDBOX_URL },
      staging: { endpoint: process.env.ENVMAP_STAGING_URL },
      production: { endpoint: process.env.ENVMAP_PRODUCTION_URL },
    };
  }

  async getFlag(env: EnvName, ns: string, key: string): Promise<unknown> {
    return this.request<unknown>(env, 'GET', `/envmap/api/v1/namespaces/${ns}/flags/${key}`);
  }

  private async request<T>(env: EnvName, method: 'GET' | 'POST', path: string): Promise<T> {
    const cfg = this.perEnv[env];
    const url = `${cfg.endpoint}${path}`;
    const response = await fetch(url, { method });
    return (await response.json()) as T;
  }
}
