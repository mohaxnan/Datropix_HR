import { useState } from 'react';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { fieldErrors, refusalKey } from './loansModel';

/**
 * Saving one change of a loan from a dialog. The server's answer is the new loan; a refusal becomes the
 * errors of the form's fields, a sentence (`refused`), or the general failure message. `onRefused` reads
 * the loan again: a refusal often means that it changed meanwhile.
 */
export function useLoanSave<F extends string>({ fields, onRefused }: { fields: readonly F[]; onRefused: () => void }) {
  const [saving, setSaving] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<F, string>>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  /** True when the form had errors: `FormDialog` then moves the focus to the first one. */
  async function save<T>(call: () => Promise<ClientResult<T>>, onDone: (data: T) => void): Promise<boolean> {
    setSaving(true);
    setErrors({});
    setRefused(null);
    setFailure(null);
    const outcome = await callApi(call);
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const key = refusalKey(outcome.failure);
    const wrong = key ? {} : fieldErrors(outcome.failure, fields);
    if (key) setRefused(key);
    else if (Object.keys(wrong).length > 0) setErrors(wrong);
    else setFailure(outcome.failure);
    if (key) onRefused();
    return Object.keys(wrong).length > 0;
  }

  return { saving, errors, setErrors, refused, failure, save };
}
