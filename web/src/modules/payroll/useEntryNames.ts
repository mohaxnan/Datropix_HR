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
  group: string | undefined;
  /** null = the names could not be read. */
  list: EntryNameList | null;
}

async function read(client: ApiClient, kind: EntryKind, q: string, group: string | undefined): Promise<Answer> {
  const outcome = await callApi(() => payrollApi.entryNames(client, kind, q, group));
  return { kind, q, group, list: outcome.ok ? outcome.data : null };
}

/**
 * What to offer while HR types: the names the company remembers, then the listed types, for ONE kind.
 * The listed types need no answer from the server, so the field works at once and without it.
 * `group`: the pay group of the run, whose way of paying each addition comes with its name.
 */
export function useEntryNames(kind: EntryKind, typed: string, labelOf: (code: string) => string, group?: string) {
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
      () => void read(client, kind, q, group).then((next) => (active ? setAnswer(next) : undefined)),
      q ? 250 : 0,
    );
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, kind, q, group, asks, visit]);

  useEffect(() => {
    const onVisibility = () => (document.visibilityState === 'visible' ? setVisit((n) => n + 1) : undefined);
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);

  const current = answer?.kind === kind && answer.group === group && answer.list ? { q: answer.q, list: answer.list } : null;
  /** The server answered for exactly this text. */
  const settled = current !== null && current.q === q;
  const key = nameKey(q);
  /** With what a hand-written penalty has to warn of, also when the server cannot be asked. */
  const listed = (): EntryName[] =>
    kind === 'OVERTIME' ? [] : ENTRY_TYPES[kind].map((code) => ({ code, kind, name_ar: labelOf(code), name_en: null, listed: true, ...(code === 'DED_READY_PENALTY' ? { also_taken_by_system: 'DISCIPLINARY_DEDUCTION' } : {}) }));
  // The company's own names first (T-0170), then the types every company has.
  const given = current?.list.items ?? listed();
  const offered = [...given.filter((item) => !item.listed), ...given.filter((item) => item.listed)];
  return {
    items: settled ? offered : offered.filter((item) => nameContains(item, key)),
    settled,
    /** The server did not say: only the listed types are offered. */
    failed: answer !== null && answer.kind === kind && answer.q === q && answer.group === group && answer.list === null,
    /** Reads the names again: what was known of one is no longer so. */
    again: () => setVisit((n) => n + 1),
    /** Another number each time they are read again. */
    visit,
    /** The same name exists for the other kind: the two stay apart. */
    otherKind: settled ? current.list.other_kind : null,
  };
}
