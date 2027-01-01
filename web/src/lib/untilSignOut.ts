// What a person left on a page of this browser and wants back at the next visit, but nobody after him: each key names the
// membership (one person in one company), and signing out takes everything away. A session that only ran out keeps it.
// Blocked storage means that nothing is remembered.

const PREFIX = 'datropix.until-sign-out.';

export const keyUntilSignOut = (what: string, who: string) => `${PREFIX}${what}.${who}`;

export function readUntilSignOut(what: string, who: string | undefined): unknown {
  if (!who) return null;
  try {
    return JSON.parse(window.localStorage.getItem(keyUntilSignOut(what, who)) ?? 'null') as unknown;
  } catch {
    return null;
  }
}

export function keepUntilSignOut(what: string, who: string | undefined, value: unknown): void {
  if (!who) return;
  try {
    window.localStorage.setItem(keyUntilSignOut(what, who), JSON.stringify(value));
  } catch {
    // The choice lasts as long as the page.
  }
}

/** Of everybody who used this browser. */
export function forgetAtSignOut(): void {
  try {
    for (const key of Object.keys(window.localStorage)) if (key.startsWith(PREFIX)) window.localStorage.removeItem(key);
  } catch {
    // Nothing was kept.
  }
}
