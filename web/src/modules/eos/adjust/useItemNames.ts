import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { nameKey } from '@/modules/payroll/entryName';
import type { EntryName } from '@/modules/payroll/payrollTypes';
import { eosApi } from '../eosApi';
import type { EntryKind } from '../eosTypes';

/** The names a settlement may use for an addition or a deduction, by what is typed. Read again when the person comes back to this window. */
export function useItemNames(settlementId: string, kind: EntryKind, typed: string, asks: boolean) {
  const client = useApiClient();
  const [answer, setAnswer] = useState<{ q: string; items: EntryName[] | null; failure: ApiFailure | null } | null>(null);
  const [visit, setVisit] = useState(0);
  const q = typed.trim();

  useEffect(() => {
    if (!asks) return;
    let active = true;
    // Typing a word sends one request.
    const timer = window.setTimeout(
      () =>
        void callApi(() => eosApi.items(client, settlementId, kind, q || undefined)).then((outcome) => {
          if (active) setAnswer(outcome.ok ? { q, items: outcome.data.items, failure: null } : { q, items: null, failure: outcome.failure });
        }),
      q ? 250 : 0,
    );
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, settlementId, kind, q, asks, visit]);

  useEffect(() => {
    const onVisibility = () => (document.visibilityState === 'visible' ? setVisit((n) => n + 1) : undefined);
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);

  const key = nameKey(q);
  // The server adds the types every company has to every answer: only what holds the typed letters is shown.
  const items = (answer?.items ?? []).filter((one) => !key || nameKey(one.name_ar).includes(key) || nameKey(one.name_en ?? '').includes(key));
  return {
    items,
    /** The server answered for exactly this text. */
    settled: answer !== null && answer.q === q && answer.items !== null,
    failure: answer?.failure ?? null,
    again: () => setVisit((n) => n + 1),
  };
}
