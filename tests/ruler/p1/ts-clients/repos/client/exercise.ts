// Calls every client method once, so each request reaches the server of its base.
import { initializeCfgCtor } from './cfgctor.ts';
import { cfgPing } from './cfgkey.ts';
import { CfgMap } from './cfgmap.ts';
import { makeCfgOr } from './cfgor.ts';
import { environmentConfig } from './config.ts';
import { makeEnvCtor } from './envctor.ts';
import { ping as pingDirect } from './envdirect.ts';
import { EnvField } from './envfield.ts';
import { EnvHelper } from './envhelper.ts';
import { EnvMap } from './envmap.ts';
import { makeEnvOr } from './envor.ts';
import { ping as pingReplaced } from './envreplace.ts';
import { Returned, table } from './unread.ts';

const config = environmentConfig();
// Computed, so no call site writes a part of a path or the environment that is picked.
const first = String(1);
const second = String(2);
const third = String(3);
const sandbox = ['SANDBOX'][0].toLowerCase() as 'sandbox';

await pingDirect();
await new EnvField().items();
await new EnvHelper().addMember(first, second, third);
await makeEnvCtor().users();
await pingReplaced();
await cfgPing(config);
await new EnvMap().getFlag(sandbox, first, second);
await makeEnvOr().getFile(first, second);
await initializeCfgCtor(config).createUser(first);
await new CfgMap({ config }).getFlag(sandbox, first, second);
await makeCfgOr(config).getFile(first, second);
await new Returned().get();
await table.get('parameter')!(String(process.env.UNREAD_PARAMETER_URL));
await table.get('method')!(['put'][0].toUpperCase());
await table.get('url')!(`${process.env.UNREAD_NOPATH_URL}/unread/no-path`);
