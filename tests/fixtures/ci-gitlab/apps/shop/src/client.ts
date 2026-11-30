export function check() {
  return fetch(`${process.env.WEB_URL}/status`);
}
