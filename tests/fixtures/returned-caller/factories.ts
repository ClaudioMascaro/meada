export function make(opts) {
  return async (req, res) => {
    const response = await fetch(opts.url + '/tasks');
    res.json(await response.json());
  };
}
