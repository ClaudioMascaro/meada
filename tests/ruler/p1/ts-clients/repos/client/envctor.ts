// The base is a parameter of the constructor, and a factory in the same file passes it an
// environment variable.
export class EnvCtor {
  private baseUrl: string | undefined;

  constructor(baseUrl: string | undefined) {
    this.baseUrl = baseUrl;
  }

  async users(): Promise<void> {
    const url = `${this.baseUrl}/envctor/users`;
    await fetch(url, { method: 'POST' });
  }
}

export const makeEnvCtor = (): EnvCtor => {
  return new EnvCtor(process.env.ENVCTOR_API_URL);
};
