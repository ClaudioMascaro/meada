// As envfield, and the call goes through a private helper that takes the method and the path.
export class EnvHelper {
  private readonly baseUrl = process.env.ENVHELPER_API_URL;

  async addMember(org: string, slug: string, user: string): Promise<void> {
    await this.send<void>('PUT', `/envhelper/orgs/${org}/teams/${slug}/memberships/${user}`);
  }

  private async send<T>(method: string, path: string): Promise<T> {
    const response = await fetch(`${this.baseUrl}${path}`, { method });
    return (await response.json()) as T;
  }
}
