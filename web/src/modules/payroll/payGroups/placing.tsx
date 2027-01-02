import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_MAX_PAGE } from '../payrollApi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, placeRefusal } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

export interface Person {
  id: string;
  /** Name and employee number. */
  label: string;
  /** The employee number, to find him again. */
  code: string;
  /** The group that pays him from the chosen month on, as the reader saw it; the server moves him from no other one. */
  expected?: string;
  /** A move that is saved already and stays: from that month on another group pays him. */
  until?: { group: string; month: string };
}

/** What became of one person: placed, refused with the sentence why, no answer came so it is not known, or it stopped before him. */
export interface Placed {
  person: Person;
  month: string;
  result: 'moved' | 'refused' | 'unknown' | 'untried';
  why?: string;
}

/** What the page says when the panel closes. */
export interface PlacingSummary {
  message: string;
  /** False: somebody was not moved, or it is not known. */
  complete: boolean;
  /** Who is in the group now, each from his month on. */
  moved: readonly Placed[];
}

/** An answer that never came, or a server that broke off: the change may be saved or not. */
const isLost = (failure: ApiFailure) => failure.kind === 'error' && (failure.code === 'NETWORK' || failure.code === 'INTERNAL');

/**
 * Several people into one group from one month on. The server takes one person at a time, so each has his own answer: a
 * refusal of one leaves the others in place. It stops where going on makes no sense (no right, the group is off, no answer).
 */
export function usePlacing(group: PayGroup) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const groupName = useGroupName();
  const [results, setResults] = useState<readonly Placed[]>([]);
  const [progress, setProgress] = useState<{ at: number; of: number } | null>(null);
  /** Concerns everybody: what stopped it. */
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [groupOff, setGroupOff] = useState(false);

  /** Returns who is not placed yet, and what to say of everybody, those of earlier tries included. */
  async function place(people: readonly Person[], month: string, /** Another group than that of the page. */ to: PayGroup = group): Promise<{ rest: Person[]; summary: PlacingSummary | null }> {
    setFailure(null);
    setGroupOff(false);
    // Whose answer was lost stays not known until an answer comes, also when he is not tried again.
    const all = new Map(results.filter(({ result }) => result === 'moved' || result === 'unknown').map((one) => [one.person.id, one]));
    const everLost = new Set(results.filter((one) => one.result === 'unknown').map(({ person }) => person.id));
    const wasLost = new Set(results.filter((one) => one.result === 'unknown' && one.month === month).map(({ person }) => person.id));
    const rest: Person[] = [];
    for (const [index, person] of people.entries()) {
      setProgress({ at: index + 1, of: people.length });
      const move = (expected: string | undefined) => callApi(() => payGroupsApi.place(client, to.id, { employee_id: person.id, from_month: month, expected_pay_group_id: expected }));
      // The answer of the try before was lost: first asked whether he is in the group already, which moves nobody.
      let outcome = await move(wasLost.has(person.id) ? to.id : person.expected);
      if (wasLost.has(person.id) && !outcome.ok) {
        const found = placeRefusal(outcome.failure)?.code;
        if (found === 'ALREADY_IN_GROUP') {
          all.set(person.id, { person, month, result: 'moved' });
          continue;
        }
        if (found === 'MOVED_MEANWHILE') outcome = await move(person.expected);
      }
      if (outcome.ok) {
        all.set(person.id, { person, month: outcome.data.from_month, result: 'moved' });
        continue;
      }
      let refusal = placeRefusal(outcome.failure);
      let unread = false;
      // His first answer was lost and another month was chosen since: perhaps that try did move him (q989-1).
      if (everLost.has(person.id) && (refusal?.code === 'MOVED_MEANWHILE' || refusal?.code === 'ALREADY_IN_GROUP')) {
        const now = await callApi(() => payGroupsApi.members(client, to.id, { month, who: 'MEMBERS', q: person.code, limit: PAYROLL_MAX_PAGE }));
        const member = now.ok ? now.data.items.find(({ employee }) => employee.id === person.id) : undefined;
        if (member) {
          all.set(person.id, { person, month: member.since_month ?? month, result: 'moved' });
          continue;
        }
        if (!now.ok) {
          unread = true;
          refusal = null;
        }
      }
      rest.push(person);
      if (refusal && refusal.code !== 'GROUP_OFF') {
        const why =
          refusal.code === 'MONTH_OPENED' && !refusal.month
            ? t('groups.place.err.monthOpenedNoMonth')
            : t(`groups.place.err.${refusal.code}`, { month: refusal.month ? monthLabel(refusal.month) : '' });
        all.set(person.id, { person, month, result: 'refused', why });
        continue;
      }
      // Who could not be read again is as little known as before.
      const lost = unread || isLost(outcome.failure);
      if (lost) all.set(person.id, { person, month, result: 'unknown' });
      else if (refusal) setGroupOff(true);
      else setFailure(outcome.failure);
      const after = people.slice(index + 1);
      rest.push(...after);
      for (const one of lost ? after : [person, ...after]) if (all.get(one.id)?.result !== 'unknown') all.set(one.id, { person: one, month, result: 'untried' });
      break;
    }
    const after = [...all.values()];
    setResults(after);
    setProgress(null);
    return { rest, summary: summaryOf(after, to) };
  }

  /** What was done, what is not known and who was not reached, a line for each; null = nothing changed, as far as is known. */
  function summaryOf(all: readonly Placed[] = results, to: PayGroup = group): PlacingSummary | null {
    const of = (result: Placed['result']) => all.filter((one) => one.result === result);
    const names = (list: readonly Placed[]) => list.map(({ person }) => person.label).join(t('paySettings.people.separator'));
    const moved = of('moved');
    const unknown = of('unknown');
    if (moved.length + unknown.length === 0) return null;
    // One panel can place people from different months: each month has its own line (q976-2).
    const forGood = moved.filter(({ person }) => !person.until);
    const lines = [...new Set(forGood.map(({ month }) => month))].sort().map((month) => {
      const them = forGood.filter((one) => one.month === month);
      return them.length === 1
        ? t('groups.done.placed', { group: groupName(to), employee: them[0]!.person.label, month: monthLabel(month) })
        : t('paySettings.people.placedMany', { group: groupName(to), n: them.length, month: monthLabel(month) });
    });
    // A move that was saved before takes them on: each has his own line.
    for (const { person, month } of moved)
      if (person.until) lines.push(t('paySettings.people.saved.placedUntil', { group: groupName(to), employee: person.label, month: monthLabel(month), last: monthLabel(shiftMonth(person.until.month, -1)), next: person.until.group, from: monthLabel(person.until.month) }));
    const done = lines.length;
    if (unknown.length > 0) lines.push(t('paySettings.people.notKnown', { names: names(unknown) }));
    if (of('refused').length > 0) lines.push(t('paySettings.people.notMoved', { names: names(of('refused')) }));
    if (of('untried').length > 0) lines.push(t('paySettings.people.notTried', { names: names(of('untried')) }));
    return { message: lines.join('\n'), complete: lines.length === done, moved };
  }

  return { place, results, progress, failure, groupOff, summary: () => summaryOf() };
}

/** What became of each person after a try that did not place everybody. The reasons are few, so the names stand under them. */
export function PlacingResults({ results, groupOff }: { results: readonly Placed[]; groupOff: boolean }) {
  const { t } = usePayrollTranslation();
  const moved = results.filter(({ result }) => result === 'moved');
  const unknown = results.filter(({ result }) => result === 'unknown');
  const untried = results.filter(({ result }) => result === 'untried');
  const reasons = new Map<string, Placed[]>();
  for (const one of results) if (one.result === 'refused' && one.why) reasons.set(one.why, [...(reasons.get(one.why) ?? []), one]);
  return (
    <>
      {groupOff ? (
        <InlineMessage tone="danger" role="alert">
          {t('groups.place.err.GROUP_OFF')}
        </InlineMessage>
      ) : null}
      {unknown.length > 0 ? (
        <InlineMessage tone="warning" role="alert">
          <p className="font-semibold">{t('paySettings.people.unknown')}</p>
          <Names of={unknown} />
        </InlineMessage>
      ) : null}
      {[...reasons].map(([why, people]) => (
        <InlineMessage key={why} tone="danger" role="alert">
          <p className="font-semibold">{t('paySettings.people.refused')}</p>
          <p>{why}</p>
          <Names of={people} />
        </InlineMessage>
      ))}
      {untried.length > 0 ? (
        <InlineMessage tone="warning" role="status">
          <p className="font-semibold">{t('paySettings.people.untried')}</p>
          <Names of={untried} />
        </InlineMessage>
      ) : null}
      {moved.length > 0 ? (
        <InlineMessage tone="success" role="status">
          <p className="font-semibold">{t('paySettings.people.moved')}</p>
          <Names of={moved} />
        </InlineMessage>
      ) : null}
    </>
  );
}

function Names({ of }: { of: readonly Placed[] }) {
  return (
    <ul className="mt-1 list-disc ps-5">
      {of.map(({ person }) => (
        <li key={person.id}>
          <bdi>{person.label}</bdi>
        </li>
      ))}
    </ul>
  );
}
