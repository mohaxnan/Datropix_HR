import type { ApiClient } from '@datropix/api-client';
import { useMemo, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { payGroupsApi } from './payGroupsApi';
import { type Team, isStale, isUnknown } from './teamModel';

/** One of the two lists that are saved apart: how it is read from the answer, compared and sent. */
export interface TeamPart<D> {
  read: (team: Team) => D;
  same: (a: D, b: D) => boolean;
  send: (client: ApiClient, groupId: string, draft: D, version: number) => Promise<ClientResult<Team>>;
}

/** What came of the last save. `lost`: no answer and not readable afterwards. `notSaved`: no answer, and it is not there. */
export type TeamNote = { kind: 'saved' } | { kind: 'lost' } | { kind: 'notSaved' } | { kind: 'refused'; failure: ApiFailure } | null;

/** The other list has the same version: a change of it alone refuses this save, which is then sent again. */
const TRIES = 3;

/**
 * A list of the page while it is edited. The change remembers what was saved when it began: when that is another list
 * now, somebody else changed it (`conflict`), and nothing is written over it until the reader decides.
 */
export function useTeamPart<D>(part: TeamPart<D>, team: Team, onTeam: (team: Team) => void) {
  const client = useApiClient();
  const saved = useMemo(() => part.read(team), [part, team]);
  const [edit, setEdit] = useState<{ base: D; value: D } | null>(null);
  const [note, setNote] = useState<TeamNote>(null);
  const [saving, setSaving] = useState(false);
  const busy = useRef(false);
  const value = edit?.value ?? saved;
  const dirty = edit !== null && !part.same(edit.value, saved);
  const conflict = dirty && !part.same(edit.base, saved);

  function change(next: D) {
    if (busy.current) return;
    setNote(null);
    setEdit({ base: edit?.base ?? saved, value: next });
  }

  function discard() {
    setEdit(null);
    setNote(null);
  }

  /** `over`: the reader saw what somebody else saved and puts his own list in its place. */
  async function save({ over = false } = {}) {
    if (busy.current || !dirty || (conflict && !over)) return;
    const mine = edit.value;
    const base = over ? saved : edit.base;
    busy.current = true;
    setSaving(true);
    setNote(null);
    if (over) setEdit({ base, value: mine });
    setNote(await send(mine, base));
    busy.current = false;
    setSaving(false);
  }

  async function send(mine: D, base: D): Promise<TeamNote> {
    let version = team.version;
    for (let attempt = 1; ; attempt += 1) {
      const outcome = await callApi(() => part.send(client, team.pay_group_id, mine, version));
      if (outcome.ok) {
        onTeam(outcome.data);
        setEdit(null);
        return { kind: 'saved' };
      }
      const stale = isStale(outcome.failure);
      if (!stale && !isUnknown(outcome.failure)) return { kind: 'refused', failure: outcome.failure };
      const fresh = await callApi(() => payGroupsApi.team(client, team.pay_group_id));
      if (!fresh.ok) return stale ? { kind: 'refused', failure: outcome.failure } : { kind: 'lost' };
      onTeam(fresh.data);
      const now = part.read(fresh.data);
      if (part.same(now, mine)) {
        setEdit(null);
        return { kind: 'saved' };
      }
      // Somebody else changed this list: `conflict` tells it.
      if (!part.same(now, base)) return null;
      if (!stale) return { kind: 'notSaved' };
      if (attempt === TRIES) return { kind: 'refused', failure: outcome.failure };
      version = fresh.data.version;
    }
  }

  return { saved, value, dirty, conflict, saving, note, change, discard, save };
}

export type TeamEditing<D> = ReturnType<typeof useTeamPart<D>>;
