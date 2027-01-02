import { useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure } from '@/lib/apiResult';
import { randomId } from '@/lib/randomId';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { fieldErrors, refusalOf } from './adjustModel';

/**
 * One change of a draft settlement, sent from an open dialog. When the answer never came nobody knows whether it was saved: the form
 * then keeps what was sent, and the next press sends exactly that again. It is stored once (a key for what is added, the version for
 * what is changed), so a refusal of the second try can mean that the first one arrived: `landed` looks for it in the settlement.
 */
export function useDraftSave<F extends string>({
  settlement,
  fields,
  onRead,
  onDone,
}: {
  settlement: Settlement;
  fields: readonly F[];
  /** The settlement as it was read again, for the page behind. */
  onRead: (now: Settlement) => void;
  onDone: (now: Settlement) => void;
}) {
  const client = useApiClient();
  const [key] = useState(randomId);
  const [saving, setSaving] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<F, string>>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** An answer was lost: it may be saved. */
  const [unsure, setUnsure] = useState(false);
  const last = useRef<{ send: (key: string) => Promise<ClientResult<Settlement>>; landed: (now: Settlement) => boolean } | null>(null);

  /** True when the form had errors: `FormDialog` then moves the focus to the first one. */
  async function save(send: (key: string) => Promise<ClientResult<Settlement>>, landed: (now: Settlement) => boolean): Promise<boolean> {
    const mine = unsure && last.current ? last.current : { send, landed };
    last.current = mine;
    setSaving(true);
    setErrors({});
    setRefused(null);
    setFailure(null);
    const outcome = await callApi(() => mine.send(key));
    if (outcome.ok) {
      setSaving(false);
      setUnsure(false);
      onDone(outcome.data);
      return false;
    }
    if (isUnsure(outcome.failure)) {
      setSaving(false);
      setUnsure(true);
      return false;
    }
    const wrong = fieldErrors(outcome.failure, fields);
    const sentence = refusalOf(outcome.failure);
    if (unsure || sentence) {
      const now = await callApi(() => eosApi.get(client, settlement.id));
      if (unsure && !now.ok) {
        // The second try says nothing about the first one, and the settlement cannot be read.
        setSaving(false);
        return false;
      }
      if (now.ok && unsure && mine.landed(now.data)) {
        setSaving(false);
        setUnsure(false);
        onDone(now.data);
        return false;
      }
      if (now.ok) onRead(now.data);
    }
    setSaving(false);
    setUnsure(false);
    if (sentence) setRefused(sentence);
    else if (Object.keys(wrong).length > 0) {
      setErrors(wrong);
      return true;
    } else setFailure(outcome.failure);
    return false;
  }

  return { saving, errors, setErrors, refused, setRefused, failure, unsure, save };
}
