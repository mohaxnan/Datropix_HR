import type { ApiClient } from '@datropix/api-client';
import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { MAX_ENTRY_NAME, nameContains, nameKey } from './entryName';
import { payrollApi } from './payrollApi';
import { ENTRY_TYPES } from './payrollModel';
import type { EntryKind, EntryName, EntryNameList } from './payrollTypes';

interface Answer {
  kind: EntryKind;
  q: string;
  /** null = the names could not be read. */
  list: EntryNameList | null;
}

async function read(client: ApiClient, kind: EntryKind, q: string): Promise<Answer> {
  const outcome = await callApi(() => payrollApi.entryNames(client, kind, q));
  return { kind, q, list: outcome.ok ? outcome.data : null };
}

/**
 * What to offer while HR types: the names the company remembers, then the listed types, for ONE kind.
 * The listed types need no answer from the server, so the field works at once and without it.
 */
export function useEntryNames(kind: EntryKind, typed: string, labelOf: (code: string) => string) {
  const client = useApiClient();
  const [answer, setAnswer] = useState<Answer | null>(null);
  const q = typed.trim();
  /** Goes up when the person comes back to this window, perhaps from the page of the names. */
  const [visit, setVisit] = useState(0);
  const asks = kind !== 'OVERTIME' && [...q].length <= MAX_ENTRY_NAME;

  useEffect(() => {
    if (!asks) return;
    let active = true;
    // Debounced: typing a word sends one request.
    const timer = window.setTimeout(
      () => void read(client, kind, q).then((next) => (active ? setAnswer(next) : undefined)),
      q ? 250 : 0,
    );
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, kind, q, asks, visit]);

  useEffect(() => {
    const onVisibility = () => (document.visibilityState === 'visible' ? setVisit((n) => n + 1) : undefined);
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);

  const current = answer?.kind === kind && answer.list ? { q: answer.q, list: answer.list } : null;
  /** The server answered for exactly this text. */
  const settled = current !== null && current.q === q;
  const key = nameKey(q);
  const listed = (): EntryName[] =>
    kind === 'OVERTIME' ? [] : ENTRY_TYPES[kind].map((code) => ({ code, kind, name_ar: labelOf(code), name_en: null, listed: true }));
  // The company's own names first (T-0170), then the types every company has.
  const given = current?.list.items ?? listed();
  const offered = [...given.filter((item) => !item.listed), ...given.filter((item) => item.listed)];
  return {
    items: settled ? offered : offered.filter((item) => nameContains(item, key)),
    settled,
    /** The same name exists for the other kind: the two stay apart. */
    otherKind: settled ? current.list.other_kind : null,
  };
}
