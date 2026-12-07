// As envor, each alternative a key of the application's configuration.
import type { Config } from './config.ts';

interface ApiConfig {
  baseUrl: string;
  token: string;
}

export class CfgOr {
  readonly config: ApiConfig;

  constructor(config: ApiConfig) {
    this.config = config;
  }

  async getFile(repo: string, filePath: string): Promise<unknown> {
    const path = `/cfgor/repositories/${repo}/contents/${filePath}`;
    return this.doRequest('GET', path);
  }

  private async doRequest(method: string, path: string): Promise<unknown> {
    const url = `${this.config.baseUrl}${path}`;
    const response = await fetch(url, { method });
    return response.json();
  }
}

export function makeCfgOr(config: Config): CfgOr {
  const baseUrl =
    config.getOptionalString('app.cfgor.host') ||
    config.getOptionalString('app.cfgor.apiBaseUrl') ||
    'http://fallback.example.test';
  return new CfgOr({ baseUrl, token: '' });
}
