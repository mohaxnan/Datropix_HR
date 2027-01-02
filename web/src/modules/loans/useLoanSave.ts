import { useRef, useState } from 'react';
import { type ApiFailure, type ClientResult, callApi, isUnsure } from '@/lib/apiResult';
import type { Doubt, Look } from './lostAnswer';
import { fieldErrors, refusalKey } from './loansModel';

/**
 * Saving one change of a loan from a dialog. The server's answer is the new loan; a refusal becomes the
 * errors of the form's fields, a sentence (`refused`), or the general failure message. `onRefused` reads
 * the loan again: a refusal often means that it changed meanwhile.
 * With `look` an answer that never came is looked up. `doubt` says what is known then: while it is `unknown` the next press
 * only looks again, and nothing is sent. `inDoubt`: an earlier dialog was left that way, so this one starts there.
 */
export function useLoanSave<F extends string>({ fields, onRefused, inDoubt = false }: { fields: readonly F[]; onRefused: () => void; inDoubt?: boolean }) {
  const [saving, setSaving] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<F, string>>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const [doubt, setDoubt] = useState<Doubt | null>(inDoubt ? 'unknown' : null);
  /** An answer was lost: a refusal after it may be about what was saved then. */
  const lost = useRef(inDoubt);

  /** True when the form had errors: `FormDialog` then moves the focus to the first one. `onNotTaken`: the server answered that it did not take what was sent. */
  async function save<T>(call: () => Promise<ClientResult<T>>, onDone: (data: T) => void, look?: () => Promise<Look<T>>, onNotTaken?: () => void): Promise<boolean> {
    setSaving(true);
    setErrors({});
    setRefused(null);
    setFailure(null);
    const settled = (seen: Look<T>): boolean => {
      setSaving(false);
      if (seen.kind === 'saved') {
        lost.current = false;
        setDoubt(null);
        onDone(seen.data);
        return true;
      }
      setDoubt(seen.kind);
      if (seen.kind !== 'unknown') onRefused();
      return false;
    };
    if (look && doubt === 'unknown') {
      settled(await look());
      return false;
    }
    setDoubt(null);
    const outcome = await callApi(call);
    if (outcome.ok) {
      setSaving(false);
      onDone(outcome.data);
      return false;
    }
    const unsure = isUnsure(outcome.failure);
    if (!unsure) onNotTaken?.();
    if (look && (unsure || lost.current)) {
      lost.current = true;
      const seen = await look();
      if (unsure || seen.kind !== 'notSaved') {
        settled(seen);
        return false;
      }
    }
    setSaving(false);
    const wrong = fieldErrors(outcome.failure, fields);
    if (Object.keys(wrong).length > 0) {
      setErrors(wrong);
      return true;
    }
    const key = refusalKey(outcome.failure);
    if (key) {
      setRefused(key);
      onRefused();
    } else setFailure(outcome.failure);
    return false;
  }

  /** Closing in doubt: what stands behind the dialog is read again, as it may be another by now. */
  const closing = (onClose: () => void) => () => {
    if (doubt === 'unknown') onRefused();
    onClose();
  };

  return { closing, saving, errors, setErrors, refused, failure, doubt, save };
}
