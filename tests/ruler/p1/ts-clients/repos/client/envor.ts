// The base is a field of an object the constructor keeps whole, built by a factory from a chain of
// alternatives, and the call goes through a helper.
interface ApiConfig {
  baseUrl: string;
  token: string;
}

export class EnvOr {
  readonly config: ApiConfig;

  constructor(config: ApiConfig) {
    this.config = config;
  }

  async getFile(repo: string, filePath: string): Promise<unknown> {
    const path = `/envor/repositories/${repo}/contents/${filePath}`;
    return this.doRequest('GET', path);
  }

  private async doRequest(method: string, path: string): Promise<unknown> {
    const url = `${this.config.baseUrl}${path}`;
    const response = await fetch(url, { method });
    return response.json();
  }
}

export function makeEnvOr(): EnvOr {
  const baseUrl =
    process.env.ENVOR_HOST ||
    process.env.ENVOR_API_BASE_URL ||
    'http://fallback.example.test';
  return new EnvOr({ baseUrl, token: '' });
}
