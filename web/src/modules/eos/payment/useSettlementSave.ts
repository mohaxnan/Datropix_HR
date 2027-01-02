import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure } from '@/lib/apiResult';
import { randomId } from '@/lib/randomId';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { type Seen, refusalOf, serverFieldErrors } from './paymentModel';

/** What is known after an answer that never came. `unknown`: the settlement could not be read. */
export type Doubt = 'unknown' | Exclude<Seen['kind'], 'saved'>;

/**
 * One payment record, or its reversal, sent from an open dialog. Every try carries the same key, so the server stores it
 * once. An answer that never came is looked up in the settlement; while that cannot be read, the next press only looks
 * again and nothing is sent. `onRead`: the settlement as it was read again, for the page behind.
 */
export function useSettlementSave<F extends string>({
  settlement,
  fields,
  onRead,
  onDone,
}: {
  settlement: Settlement;
  fields: readonly F[];
  onRead: (now: Settlement) => void;
  /** `same`: what is recorded is what was sent last. */
  onDone: (now: Settlement, same: boolean) => void;
}) {
  const client = useApiClient();
  const [key] = useState(randomId);
  const [saving, setSaving] = useState(false);
  const [errors, setErrors] = useState<Partial<Record<F, string>>>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [doubt, setDoubt] = useState<Doubt | null>(null);
  /** It was refused as things stand, and how they stand could not be read. */
  const [unread, setUnread] = useState(false);

  /** True when the form had errors: `FormDialog` then moves the focus to the first one. */
  async function save(send: (key: string) => Promise<ClientResult<Settlement>>, see: (now: Settlement) => Seen): Promise<boolean> {
    setSaving(true);
    setErrors({});
    setRefused(null);
    setFailure(null);

    async function look(): Promise<false> {
      const now = await callApi(() => eosApi.get(client, settlement.id));
      setSaving(false);
      if (!now.ok) {
        setDoubt('unknown');
        return false;
      }
      const seen = see(now.data);
      if (seen.kind === 'saved') onDone(now.data, seen.same);
      else {
        setDoubt(seen.kind);
        onRead(now.data);
      }
      return false;
    }

    if (doubt === 'unknown') return look();
    const outcome = await callApi(() => send(key));
    if (outcome.ok) {
      setSaving(false);
      onDone(outcome.data, true);
      return false;
    }
    // KEY_REUSED: an earlier try of this dialog is stored with other content.
    const reused = outcome.failure.details.some(({ code }) => code === 'KEY_REUSED');
    if (isUnsure(outcome.failure) || reused) return look();
    setDoubt(null);
    const wrong = serverFieldErrors(outcome.failure, fields);
    if (Object.keys(wrong).length > 0) {
      setSaving(false);
      setErrors(wrong);
      return true;
    }
    const sentence = refusalOf(outcome.failure);
    if (sentence) {
      const now = await callApi(() => eosApi.get(client, settlement.id));
      if (now.ok) onRead(now.data);
      setUnread(!now.ok);
      setRefused(sentence);
    } else setFailure(outcome.failure);
    setSaving(false);
    return false;
  }

  return { saving, errors, setErrors, refused, failure, doubt, inDoubt: doubt !== null || unread, save };
}
