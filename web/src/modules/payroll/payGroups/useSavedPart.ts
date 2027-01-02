import type { ApiClient } from '@datropix/api-client';
import { useMemo, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { isStale, isUnknown } from './teamModel';

/** One of several parts of an answer `T` that are saved apart against one version: how it is read, compared and sent. */
export interface SavedPart<T, D> {
  read: (now: T) => D;
  same: (a: D, b: D) => boolean;
  /** `now`: what the server has as far as is known, with its version and the other parts. */
  send: (client: ApiClient, now: T, draft: D) => Promise<ClientResult<T>>;
  load: (client: ApiClient, now: T) => Promise<ClientResult<T>>;
}

/** What came of the last save. `lost`: no answer and not readable afterwards. `notSaved`: no answer, and it is not there. */
export type SaveNote = { kind: 'saved' } | { kind: 'lost' } | { kind: 'notSaved' } | { kind: 'refused'; failure: ApiFailure } | null;

/** The other parts have the same version: a change of them alone refuses this save, which is then sent again. */
const TRIES = 3;

/**
 * A part of the page while it is edited. The change remembers what was saved when it began: when that is something else
 * now, somebody else changed it (`conflict`), and nothing is written over it until the reader decides.
 * `locked`: one button saves this part with others. It is sent as it stood at the press, so until its turn is over it takes nothing new.
 */
export function useSavedPart<T, D>(part: SavedPart<T, D>, answer: T, onAnswer: (answer: T) => void, locked = false) {
  const client = useApiClient();
  const saved = useMemo(() => part.read(answer), [part, answer]);
  const [edit, setEdit] = useState<{ base: D; value: D } | null>(null);
  const [note, setNote] = useState<SaveNote>(null);
  const [saving, setSaving] = useState(false);
  const busy = useRef(false);
  /** Sent, and nobody knows whether it was saved: the server may have this or what was there before. */
  const unsure = useRef<{ value: D } | null>(null);
  const value = edit?.value ?? saved;
  const dirty = edit !== null && !part.same(edit.value, saved);
  const conflict = dirty && !part.same(edit.base, saved);

  function change(next: D) {
    if (busy.current || locked) return;
    setNote(null);
    setEdit({ base: edit?.base ?? saved, value: next });
  }

  function discard() {
    if (busy.current || locked) return;
    setEdit(null);
    setNote(null);
  }

  /** Chosen and saved in one: nothing waits for a button. */
  async function put(next: D) {
    if (busy.current || locked) return;
    const base = edit?.base ?? saved;
    setEdit({ base, value: next });
    // Somebody else's change is still asked about: this one waits with it.
    if (conflict) return;
    // What is shown as saved is only known to be so while no save is in doubt.
    if (part.same(next, saved) && !unsure.current) return discard();
    await run(next, base);
  }

  /** `over`: the reader saw what somebody else saved and puts his own change in its place. */
  async function save({ over = false } = {}) {
    if (busy.current || locked || !dirty || (conflict && !over)) return;
    const mine = edit.value;
    const base = over ? saved : edit.base;
    if (over) setEdit({ base, value: mine });
    await run(mine, base);
  }

  /** For one button over several parts: `from` is what the save before this one brought back. Gives what the server has afterwards. */
  async function saveAfter(from: T): Promise<{ done: boolean; now: T }> {
    if (!dirty) return { done: true, now: from };
    const there = part.read(from);
    // Somebody else's change is asked about here first, as by its own button.
    if (busy.current || conflict || (!part.same(there, edit.base) && !part.same(there, edit.value))) return { done: false, now: from };
    return run(edit.value, edit.base, from);
  }

  async function run(mine: D, base: D, from = answer) {
    busy.current = true;
    setSaving(true);
    setNote(null);
    const { came, now } = await send(mine, base, from);
    unsure.current = came?.kind === 'lost' ? { value: mine } : came?.kind === 'refused' ? unsure.current : null;
    setNote(came);
    busy.current = false;
    setSaving(false);
    return { done: came?.kind === 'saved', now };
  }

  async function send(mine: D, base: D, from: T): Promise<{ came: SaveNote; now: T }> {
    let known = from;
    for (let attempt = 1; ; attempt += 1) {
      const outcome = await callApi(() => part.send(client, known, mine));
      if (outcome.ok) {
        onAnswer(outcome.data);
        setEdit(null);
        return { came: { kind: 'saved' }, now: outcome.data };
      }
      const stale = isStale(outcome.failure);
      if (!stale && !isUnknown(outcome.failure)) return { came: { kind: 'refused', failure: outcome.failure }, now: known };
      const fresh = await callApi(() => part.load(client, known));
      if (!fresh.ok) return { came: stale ? { kind: 'refused', failure: outcome.failure } : { kind: 'lost' }, now: known };
      onAnswer(fresh.data);
      known = fresh.data;
      const now = part.read(known);
      if (part.same(now, mine)) {
        setEdit(null);
        return { came: { kind: 'saved' }, now: known };
      }
      // Somebody else changed this part: `conflict` tells it. The own save that was in doubt is nobody else's.
      if (!part.same(now, base) && !(unsure.current && part.same(now, unsure.current.value))) return { came: null, now: known };
      if (!stale) return { came: { kind: 'notSaved' }, now: known };
      if (attempt === TRIES) return { came: { kind: 'refused', failure: outcome.failure }, now: known };
    }
  }

  /** `saving`: nothing can be changed now. `sending`: this part itself is on its way. */
  return { saved, value, dirty, conflict, saving: saving || locked, sending: saving, note, change, put, discard, save, saveAfter };
}

export type Editing<D> = Omit<ReturnType<typeof useSavedPart<unknown, D>>, 'saveAfter'>;
