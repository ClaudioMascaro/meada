// A module constant read from the environment, used in the call.
const base = process.env.ENVDIRECT_API_URL;

export async function ping(): Promise<void> {
  await fetch(`${base}/envdirect/ping`, { method: 'GET' });
}
