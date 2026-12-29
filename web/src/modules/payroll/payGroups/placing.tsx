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

/** What became of one person: placed, refused with the sentence why, or no answer came, so it is not known. */
export interface Placed {
  person: Person;
  month: string;
  result: 'moved' | 'refused' | 'unknown';
  why?: string;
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

  const moved = results.filter(({ result }) => result === 'moved');

  /** Returns the people that are placed now, those of earlier tries included, and who is not. */
  async function place(people: readonly Person[], month: string): Promise<{ moved: Placed[]; rest: Person[] }> {
    setFailure(null);
    setGroupOff(false);
    const all = new Map(results.filter(({ result }) => result === 'moved').map((one) => [one.person.id, one]));
    const wasLost = new Set(results.filter((one) => one.result === 'unknown' && one.month === month).map(({ person }) => person.id));
    const rest: Person[] = [];
    for (const [index, person] of people.entries()) {
      setProgress({ at: index + 1, of: people.length });
      const outcome = await callApi(() => payGroupsApi.place(client, group.id, { employee_id: person.id, from_month: month }));
      if (outcome.ok) {
        all.set(person.id, { person, month: outcome.data.from_month, result: 'moved' });
        continue;
      }
      const refusal = placeRefusal(outcome.failure);
      // The answer of the try before was lost, and he is in the group: that try did it.
      if (refusal?.code === 'ALREADY_IN_GROUP' && wasLost.has(person.id)) {
        all.set(person.id, { person, month, result: 'moved' });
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
      if (isLost(outcome.failure)) all.set(person.id, { person, month, result: 'unknown' });
      else if (refusal) setGroupOff(true);
      else setFailure(outcome.failure);
      rest.push(...people.slice(index + 1));
      break;
    }
    const after = [...all.values()];
    setResults(after);
    setProgress(null);
    return { moved: after.filter(({ result }) => result === 'moved'), rest };
  }

  /** What was done, in one sentence; null = nobody was placed. */
  function sentence(done: readonly Placed[] = moved): string | null {
    const first = done[0];
    if (!first) return null;
    return done.length === 1
      ? t('groups.done.placed', { group: groupName(group), employee: first.person.label, month: monthLabel(first.month) })
      : t('paySettings.people.placedMany', { group: groupName(group), n: done.length, month: monthLabel(first.month) });
  }

  return { place, results, progress, failure, groupOff, sentence };
}

/** What became of each person after a try that did not place everybody. The reasons are few, so the names stand under them. */
export function PlacingResults({ results, groupOff }: { results: readonly Placed[]; groupOff: boolean }) {
  const { t } = usePayrollTranslation();
  const moved = results.filter(({ result }) => result === 'moved');
  const unknown = results.filter(({ result }) => result === 'unknown');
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
