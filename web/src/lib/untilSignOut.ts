// What a person left on a page of this browser and wants back at the next visit, but nobody after him: each key names the
// membership (one person in one company), and signing out takes everything away. A session that only ran out keeps it.
// Blocked storage means that nothing is remembered.

const PREFIX = 'datropix.until-sign-out.';

/** When somebody last signed out in this browser. */
const SIGNED_OUT = 'datropix.signed-out-at';
const signedOutAt = () => {
  try {
    return window.localStorage.getItem(SIGNED_OUT);
  } catch {
    return null;
  }
};
/** As this page was loaded: signing in always loads it anew. Another value = signed out since, perhaps in another tab. */
const atLoad = signedOutAt();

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
  // A tab that is still open after the sign-out must not bring back what was taken away.
  if (!who || signedOutAt() !== atLoad) return;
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
    window.localStorage.setItem(SIGNED_OUT, String(Date.now()));
  } catch {
    // Nothing was kept.
  }
}
