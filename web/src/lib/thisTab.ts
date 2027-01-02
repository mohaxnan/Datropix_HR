import { useMemo } from 'react';
import { useOptionalSession } from '@/modules/auth/session';

// What must outlive a dialog, a page and a reload in this browser tab, and nothing longer: a send whose answer never came.
// Each key names the person and the membership (one person in one company): what he left in one company waits there while he works
// in another. Signing out takes everything away, and signing in what is of another person. Where the browser keeps nothing, it lasts
// until the page is loaded anew.

const PREFIX = 'datropix.this-tab.';
const unkept = new Map<string, string>();

function read(key: string): unknown {
  let text = unkept.get(key) ?? null;
  try {
    text ??= window.sessionStorage.getItem(key);
    return JSON.parse(text ?? 'null') as unknown;
  } catch {
    return null;
  }
}

function keep(key: string, value: unknown): void {
  const text = JSON.stringify(value);
  try {
    window.sessionStorage.setItem(key, text);
    unkept.delete(key);
  } catch {
    unkept.set(key, text);
  }
}

function drop(key: string): void {
  unkept.delete(key);
  try {
    window.sessionStorage.removeItem(key);
  } catch {
    // Nothing was kept.
  }
}

/** `except`: the user who is signed in now; what is his stays, in every company of his (q1029-13, q1045-6). */
export function forgetThisTab(except?: string): void {
  const goes = (key: string) => key.startsWith(PREFIX) && (except === undefined || !key.includes(`.${except}.`));
  for (const key of [...unkept.keys()]) if (goes(key)) unkept.delete(key);
  try {
    for (const key of Object.keys(window.sessionStorage)) if (goes(key)) window.sessionStorage.removeItem(key);
  } catch {
    // Nothing was kept.
  }
}

export interface KeptInTab<T> {
  read: () => T | null;
  keep: (value: T) => void;
  drop: () => void;
}

/** One thing of the signed-in person. It is read when asked for; a change draws nothing again. */
export function useKeptInTab<T>(what: string): KeptInTab<T> {
  const session = useOptionalSession();
  const who = session?.state.status === 'signed-in' ? `${session.state.session.user_id}.${session.state.session.membership_id}` : 'nobody';
  return useMemo(() => {
    const key = `${PREFIX}${what}.${who}`;
    return { read: () => read(key) as T | null, keep: (value: T) => keep(key, value), drop: () => drop(key) };
  }, [what, who]);
}
