// The application's configuration. A key is read from the variable of its name, in upper case with
// `_` for `.`: the name is computed, so the source gives no key its variable.
export interface Config {
  getString(key: string): string;
  getOptionalString(key: string): string | undefined;
  getConfig(key: string): Config;
}

export function environmentConfig(prefix = ''): Config {
  const read = (key: string) => process.env[(prefix + key).toUpperCase().replaceAll('.', '_')];
  return {
    getString: (key) => read(key) ?? '',
    getOptionalString: read,
    getConfig: (key) => environmentConfig(`${prefix}${key}.`),
  };
}
