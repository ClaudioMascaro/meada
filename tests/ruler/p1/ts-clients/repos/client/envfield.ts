// A field of a class read from the environment, used in the call of a method.
export class EnvField {
  private readonly baseUrl = process.env.ENVFIELD_API_URL;

  async items(): Promise<void> {
    await fetch(`${this.baseUrl}/envfield/items`, { method: 'GET' });
  }
}
