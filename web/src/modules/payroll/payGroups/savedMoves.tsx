import { useId, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, useApiLoad } from '@/lib/apiResult';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isMonth } from '../paths';
import { PAYROLL_MAX_PAGE } from '../payrollApi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PeopleFilter, payGroupsApi } from './payGroupsApi';
import type { PayGroup } from './payGroupsModel';
import { usePersonWords } from './peopleUi';
import type { Person } from './placing';
import type { GroupPerson } from './useMemberPages';

/** Somebody who is to be moved, as he was read for the month `listed`; '' = something was sent since, so he is read again. */
export interface Seen {
  person: GroupPerson;
  listed: string;
}

/**
 * The server keeps one move for each month: a move from month M replaces the one saved from M, and leaves those of other
 * months. Of a person as read FOR the month of the move:
 * - `replaced`: a move of his from exactly that month is saved. He is moved only when the reader says so.
 * - `earlier`: a saved move takes him before that month; it stays, and that group pays him until then.
 * - `later`: a saved move takes him afterwards; it stays, so the new group pays him only until then.
 */
export function savedMovesOf(at: GroupPerson, month: string, target: string | null, from: { group: string; seenThen: boolean } | null) {
  const { pay_group_id: group, since_month: since, next_move: next } = at;
  // Whoever leaves the group he was seen in for that very month: the reader names that move himself.
  const own = from !== null && group === from.group && from.seenThen;
  return {
    replaced: since === month && group !== target && !own ? { group, month } : null,
    earlier: from !== null && group !== from.group && group !== target && since !== null && since < month ? { group, month: since } : null,
    later: next && next.from_month > month && next.pay_group_id !== target ? { group: next.pay_group_id, month: next.from_month } : null,
  };
}

/** The people chosen, as they are in the month of the move: read again when they were seen for another month. */
function usePeopleAt(groupId: string, first: PeopleFilter, seen: readonly Seen[], month: string, round: number) {
  const client = useApiClient();
  const key = `${groupId} ${month} ${round}`;
  const missing = isMonth(month) ? seen.filter(({ listed }) => listed !== month) : [];
  const { state, reload } = useApiLoad<{ key: string; found: ReadonlyMap<string, GroupPerson> }>(async (): Promise<ClientResult<{ key: string; found: ReadonlyMap<string, GroupPerson> }>> => {
    const found = new Map<string, GroupPerson>();
    const isDone = () => missing.every(({ person }) => found.has(person.employee.id));
    let response = new Response();
    for (const who of [first, first === 'MEMBERS' ? 'OTHERS' : 'MEMBERS'] as const) {
      let cursor: string | undefined;
      while (!isDone()) {
        const answer = await payGroupsApi.members(client, groupId, { month, who, cursor, limit: PAYROLL_MAX_PAGE });
        if (!answer.data) return { error: answer.error, response: answer.response };
        response = answer.response;
        for (const person of answer.data.items) found.set(person.employee.id, person);
        cursor = answer.data.page.has_more ? (answer.data.page.next_cursor ?? undefined) : undefined;
        if (!cursor) break;
      }
    }
    return { data: { key, found }, response };
  }, [client, key]);
  const found = state.status === 'ready' && state.data.key === key ? state.data.found : null;
  return {
    status: missing.length === 0 || found ? ('ready' as const) : state.status === 'failed' ? ('failed' as const) : ('loading' as const),
    failure: state.status === 'failed' ? state.failure : null,
    reload,
    // In neither list: he is not employed there in that month. The server says so.
    of: ({ person, listed }: Seen) => (listed === month ? person : (found?.get(person.employee.id) ?? person)),
  };
}

interface Asked {
  /** The group whose lists are read, and the one that holds most of them. */
  groupId: string;
  first: PeopleFilter;
  seen: readonly Seen[];
  month: string;
  /** null = not chosen yet. */
  target: string | null;
  /** The group they leave and the month they were seen in it; null = they come from any group. */
  leaving: { group: string; listed: string } | null;
  groups: readonly PayGroup[];
  /** How often something was sent. */
  round: number;
}

/** Who goes, who has a move of that month saved and is left out unless the reader says so, and what is true of the others. */
export function useSavedMoves({ groupId, first, seen, month, target, leaving, groups, round }: Asked) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { labelOf, groupOf } = usePersonWords(groups);
  const at = usePeopleAt(groupId, first, seen, month, round);
  const all = seen.map((one) => {
    const person = at.of(one);
    return { id: person.employee.id, label: labelOf(person), person, ...savedMovesOf(person, month, target, leaving && { group: leaving.group, seenThen: leaving.listed === month }) };
  });
  const ready = at.status === 'ready' && isMonth(month);
  const held = ready ? all.filter(({ replaced }) => replaced) : [];
  // Said for these people, this month and this group: anything else asks again.
  const question = JSON.stringify([month, target, held.map(({ id, replaced }) => [id, replaced])]);
  const [answer, setAnswer] = useState('');
  const confirmed = held.length > 0 && answer === question;
  const going = confirmed ? all : all.filter(({ replaced }) => !replaced);
  return {
    status: at.status,
    failure: at.failure as ApiFailure | null,
    reload: at.reload,
    ready,
    held: held.map(({ id, label, replaced }) => ({ id, label, group: groupOf(replaced!.group) })),
    confirmed,
    confirm: (on: boolean) => setAnswer(on ? question : ''),
    /** What to say at the name of each, for the month chosen. */
    notes: new Map(
      ready
        ? all.flatMap(({ id, earlier, later }) => {
            const said = [
              earlier ? t('paySettings.people.saved.earlier', { group: groupOf(earlier.group), month: monthLabel(earlier.month), last: monthLabel(shiftMonth(month, -1)) }) : null,
              later ? t('paySettings.people.saved.later', { group: groupOf(later.group), month: monthLabel(later.month) }) : null,
            ].filter((one) => one !== null);
            return said.length > 0 ? [[id, said.join(' ')] as const] : [];
          })
        : [],
    ),
    people: going.map(
      ({ id, label, person, later }): Person => ({
        id,
        label,
        code: person.employee.employee_code,
        expected: person.pay_group_id,
        until: later ? { group: groupOf(later.group), month: later.month } : undefined,
      }),
    ),
    /** With what was done: who stayed because of his saved move. */
    leftOut: confirmed || held.length === 0 ? null : t('paySettings.people.saved.leftOut', { names: held.map(({ label }) => label).join(t('paySettings.people.separator')) }),
  };
}
export type SavedMoves = ReturnType<typeof useSavedMoves>;

/** The question about saved moves, in every dialog that moves somebody. */
export function SavedMovesQuestion({ moves, month, disabled, denied }: { moves: SavedMoves; month: string; disabled: boolean; denied?: string }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const id = useId();
  if (moves.status === 'loading') return <LoadingState lines={2} />;
  if (moves.status === 'failed') {
    return (
      <InlineMessage tone="danger" role="alert">
        <p>{denied && moves.failure?.kind === 'denied' ? denied : t('paySettings.people.saved.unread')}</p>
        <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={moves.reload}>
          {t('landing.retry')}
        </Button>
      </InlineMessage>
    );
  }
  if (moves.held.length === 0) return null;
  return (
    <InlineMessage tone="warning" role="status">
      <p className="font-semibold">{t('paySettings.people.saved.title', { month: monthLabel(month) })}</p>
      <ul aria-label={t('paySettings.people.saved.list')} className="mt-1 max-h-48 list-disc overflow-y-auto ps-5">
        {moves.held.map((one) => (
          <li key={one.id}>
            <bdi>{one.label}</bdi>: {t('paySettings.people.saved.to', { group: one.group, month: monthLabel(month) })}
          </li>
        ))}
      </ul>
      <label htmlFor={id} className="mt-2 flex items-center gap-2.5 font-semibold max-md:min-h-11">
        <input id={id} type="checkbox" className="block size-4 shrink-0 accent-primary" checked={moves.confirmed} disabled={disabled} onChange={(event) => moves.confirm(event.target.checked)} />
        {t('paySettings.people.saved.confirm')}
      </label>
    </InlineMessage>
  );
}
