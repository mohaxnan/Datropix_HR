// Generated demo passwords that the realm accepts (T-0292). LOCAL ONLY, like the two scripts that use it.
//
// The realm policy asks for 12 to 64 characters, no digit or symbol class. What refuses a random password is
// `passwordBlacklist`: Keycloak keeps the list in a Bloom filter, which also matches about 1 in 2,200 passwords that
// are NOT on the list (measured for the 41 entries of datropix-v1.txt; card T-0292). Only Keycloak can say which.
// So: when it refuses a generated password for that reason, draw another one and save it. The policy stays as it is.
// "Generated" is judged by the shape alone (isGenerated): a chosen value of that shape may be replaced too, and the new
// one is saved. A refused value of any other shape is kept, and the script stops and names it.

import { randomInt } from 'node:crypto';
import { closeSync, fsyncSync, openSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';

const ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
const BLACKLISTED = 'invalidPasswordBlacklistedMessage'; // `error` of Keycloak's 400 body
const MAX_DRAWS = 5;

/** 24 characters [A-Za-z0-9] from the system's secure random source, like gen() in scripts/demo-up.sh. */
export const generatePassword = () => Array.from({ length: 24 }, () => ALPHABET[randomInt(ALPHABET.length)]).join('');

/** The shape of gen() in scripts/demo-up.sh and of the CI job's `Ci` + 24 hex characters. */
export const isGenerated = (value) => /^(Ci)?[A-Za-z0-9]{24}$/.test(value);

/** The error of a refused Keycloak admin call: status and error code only, because the body can echo input. */
export async function keycloakError(method, path, response) {
  const error = new Error(`${method} ${path.split('?')[0]}: HTTP ${response.status}`);
  try {
    const code = (await response.json()).error;
    if (/^invalidPassword[A-Za-z]+$/.test(code)) {
      error.code = code;
      error.message += ` (${code})`;
    }
  } catch { /* no JSON body: the status is all there is */ }
  return error;
}

/**
 * Writes NAME=value into the env file (replaces the line, owner-only file). The new file is written beside the old one
 * and then renamed over it: when the write fails (disk full), the old file with every other password is still whole.
 */
export function setEnv(envFile, name, value) {
  const lines = readFileSync(envFile, 'utf8').split(/\r?\n/).filter((l) => l !== '' && !l.startsWith(`${name}=`));
  lines.push(`${name}=${value}`);
  const next = `${envFile}.tmp`;
  rmSync(next, { force: true });
  try {
    const fd = openSync(next, 'wx', 0o600);
    try {
      writeFileSync(fd, `${lines.join('\n')}\n`);
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(next, envFile);
  } catch (error) {
    rmSync(next, { force: true });
    throw new Error(`${envFile} could not be written (${error.code ?? error.message}); it is unchanged`);
  }
}

/**
 * Runs `send(password)` with the value of `name`. When the blacklist filter refuses a generated value, saves a new one
 * in the env file and tries again. Any other failure, and a refused hand-written value, is thrown.
 */
export async function withAcceptedPassword({ envFile, name, value, send }) {
  let current = value;
  for (let draw = 1; ; draw += 1) {
    try {
      return await send(current);
    } catch (error) {
      if (error.code !== BLACKLISTED || draw === MAX_DRAWS) throw error;
      if (!isGenerated(current)) throw new Error(`${error.message}: choose another ${name} in ${envFile}`);
      current = generatePassword();
      setEnv(envFile, name, current);
      console.error(`keycloak: the blacklist filter refused ${name} by chance; a new one is in the env file`);
    }
  }
}
