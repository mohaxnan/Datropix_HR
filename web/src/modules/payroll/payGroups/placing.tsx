import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, placeRefusal } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

export interface Person {
  id: string;
  /** Name and employee number. */
  label: string;
}

/** What became of one person: placed, refused with the sentence why, no answer came so it is not known, or it stopped before him. */
export interface Placed {
  person: Person;
  month: string;
  result: 'moved' | 'refused' | 'unknown' | 'untried';
  why?: string;
  /** The group that paid him before the move, as the server says it. */
  from?: string;
  /** The answer that named that group was lost. */
  fromLost?: boolean;
}

/** What the page says when the panel closes. */
export interface PlacingSummary {
  message: string;
  /** False: somebody was not moved, it is not known, or he came from a group nobody expected. */
  complete: boolean;
}

/** An answer that never came, or a server that broke off: the change may be saved or not. */
const isLost = (failure: ApiFailure) => failure.kind === 'error' && (failure.code === 'NETWORK' || failure.code === 'INTERNAL');

/**
 * Several people into one group from one month on. The server takes one person at a time, so each has his own answer: a
 * refusal of one leaves the others in place. It stops where going on makes no sense (no right, the group is off, no answer).
 * `leaving`: the group they are taken out of, and all groups to name the one somebody really came from.
 */
export function usePlacing(group: PayGroup, leaving?: { from: PayGroup; groups: readonly PayGroup[] }) {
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
  async function place(people: readonly Person[], month: string): Promise<{ rest: Person[]; summary: PlacingSummary | null }> {
    setFailure(null);
    setGroupOff(false);
    // Whose answer was lost stays not known until an answer comes, also when he is not tried again.
    const all = new Map(results.filter(({ result }) => result === 'moved' || result === 'unknown').map((one) => [one.person.id, one]));
    const wasLost = new Set(results.filter((one) => one.result === 'unknown' && one.month === month).map(({ person }) => person.id));
    const rest: Person[] = [];
    for (const [index, person] of people.entries()) {
      setProgress({ at: index + 1, of: people.length });
      const outcome = await callApi(() => payGroupsApi.place(client, group.id, { employee_id: person.id, from_month: month }));
      if (outcome.ok) {
        all.set(person.id, { person, month: outcome.data.from_month, result: 'moved', from: outcome.data.previous_pay_group_id });
        continue;
      }
      const refusal = placeRefusal(outcome.failure);
      // The answer of the try before was lost, and he is in the group: that try did it.
      if (refusal?.code === 'ALREADY_IN_GROUP' && wasLost.has(person.id)) {
        all.set(person.id, { person, month, result: 'moved', fromLost: true });
        continue;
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
      const lost = isLost(outcome.failure);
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
    return { rest, summary: summaryOf(after) };
  }

  /** What was done, what is not known and who was not reached, a line for each; null = nothing changed, as far as is known. */
  function summaryOf(all: readonly Placed[] = results): PlacingSummary | null {
    const of = (result: Placed['result']) => all.filter((one) => one.result === result);
    const names = (list: readonly Placed[]) => list.map(({ person }) => person.label).join(t('paySettings.people.separator'));
    const moved = of('moved');
    const unknown = of('unknown');
    if (moved.length + unknown.length === 0) return null;
    // One panel can place people from different months: each month has its own line (q976-2).
    const lines = [...new Set(moved.map(({ month }) => month))].sort().map((month) => {
      const them = moved.filter((one) => one.month === month);
      return them.length === 1
        ? t('groups.done.placed', { group: groupName(group), employee: them[0]!.person.label, month: monthLabel(month) })
        : t('paySettings.people.placedMany', { group: groupName(group), n: them.length, month: monthLabel(month) });
    });
    const done = lines.length;
    if (leaving) {
      const others = moved.filter((one) => one.from && one.from !== leaving.from.id);
      for (const id of new Set(others.map((one) => one.from))) {
        const other = leaving.groups.find((one) => one.id === id);
        lines.push(t('paySettings.people.cameFrom', { other: other ? groupName(other) : t('paySettings.people.unnamed'), group: groupName(leaving.from), names: names(others.filter((one) => one.from === id)) }));
      }
      const lost = moved.filter(({ fromLost }) => fromLost);
      if (lost.length > 0) lines.push(t('paySettings.people.cameFromLost', { group: groupName(leaving.from), names: names(lost) }));
    }
    if (unknown.length > 0) lines.push(t('paySettings.people.notKnown', { names: names(unknown) }));
    if (of('refused').length > 0) lines.push(t('paySettings.people.notMoved', { names: names(of('refused')) }));
    if (of('untried').length > 0) lines.push(t('paySettings.people.notTried', { names: names(of('untried')) }));
    return { message: lines.join('\n'), complete: lines.length === done };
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
