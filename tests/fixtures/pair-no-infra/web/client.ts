export async function items() {
  return fetch(`${process.env.API_URL}/items`);
}
