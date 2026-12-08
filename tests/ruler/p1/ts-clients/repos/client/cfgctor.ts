// The base is a parameter of the constructor, which takes its trailing slash off, and a factory in
// the same file reads it from a key of the application's configuration.
import type { Config } from './config.ts';

export class CfgCtor {
  private baseUrl: string;

  constructor(baseUrl: string) {
    this.baseUrl = baseUrl.replace(/\/$/, '');
  }

  async createUser(name: string): Promise<void> {
    const url = `${this.baseUrl}/cfgctor/service/rest/v1/security/users`;
    await fetch(url, { method: 'POST', body: JSON.stringify({ name }) });
  }
}

export const initializeCfgCtor = (config: Config): CfgCtor => {
  const baseUrl = config.getString('app.cfgctor.baseUrl');
  return new CfgCtor(baseUrl);
};
