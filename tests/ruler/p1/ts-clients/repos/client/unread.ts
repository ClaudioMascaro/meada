// Calls whose name is not written where they are made.
export class Returned {
  // Two returns that differ.
  private base(): string {
    const address = process.env.UNREAD_RETURNED_URL;
    if (!address) {
      return '';
    }
    return new URL(address).origin;
  }

  // The URL starts at a value a method returns.
  async get(): Promise<void> {
    await fetch(`${this.base()}/unread/returned`);
  }
}

// The URL starts at a parameter.
async function fromParameter(base: string): Promise<void> {
  await fetch(`${base}/unread/parameter`);
}

// The path is read and the method is not.
async function anyMethod(method: string): Promise<void> {
  await fetch(`${process.env.UNREAD_FRAGMENTS_URL}/unread/fragments`, { method });
}

// No part of the path is read.
async function anyUrl(url: string): Promise<void> {
  await fetch(url);
}

// No call site names the three functions above: each is reached through this table.
export const table = new Map([
  ['parameter', fromParameter],
  ['method', anyMethod],
  ['url', anyUrl],
]);
