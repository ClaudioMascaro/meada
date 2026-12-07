// A module constant read from the environment, with its trailing slashes taken off.
const raw = process.env.ENVREPLACE_API_URL as string;
const base = raw.replace(/\/+$/, '');

export async function ping(): Promise<void> {
  await fetch(`${base}/envreplace/ping`, { method: 'GET' });
}
