import { SearchIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import type { GroupPerson, MemberPages } from './useMemberPages';

export const headClasses = 'h-13 px-3.5 text-start text-sm font-semibold';
export const cellClasses = 'px-3.5 py-1.5 text-start align-middle';

/** A person in a table of the pay group settings: the first letter, the name, and his number under it. `about`: a fact of the list; `note`: what is particular about him. */
export function PersonCell({ name, code, about, note, noteId }: { name: string; code: string; about?: string; note?: string | null; noteId?: string }) {
  return (
    <th scope="row" className={`${cellClasses} font-normal`}>
      <span className="flex items-center gap-2.5">
        <span className="flex size-7.5 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-control" aria-hidden="true">
          {[...name.trim()][0]}
        </span>
        <span className="min-w-0 max-md:min-w-36">
          <span className="block font-semibold wrap-anywhere">{name}</span>
          <span className="block text-control text-muted-foreground">
            <Ltr>#{code}</Ltr>
          </span>
          {about ? <span className="block min-w-44 text-xs text-muted-foreground">{about}</span> : null}
          {note ? (
            <span id={noteId} className="block text-xs text-warning-fg">
              {note}
            </span>
          ) : null}
        </span>
      </span>
    </th>
  );
}

/** What a list says of a person: his name, department and present group, and a move of his that is saved already. */
export function usePersonWords(groups: readonly PayGroup[]) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const nameOf = ({ employee }: GroupPerson) => pick(employee.full_name_ar, employee.full_name_en);
  const groupOf = (id: string) => {
    const group = groups.find((one) => one.id === id);
    return group ? groupName(group) : t('paySettings.people.unnamed');
  };
  const nextMoveOf = ({ next_move: next }: GroupPerson) => (next ? t('paySettings.people.nextMove', { group: groupOf(next.pay_group_id), month: monthLabel(next.from_month) }) : null);
  return {
    nameOf,
    labelOf: (person: GroupPerson) => `${nameOf(person)} · ${person.employee.employee_code}`,
    unitOf: (person: GroupPerson) => pick(person.org_unit_name_ar ?? '', person.org_unit_name_en ?? ''),
    groupOf,
    nextMoveOf,
    /** Why no month is named for him to move to `target`, as far as this reader is told: nothing for who was never asked about. */
    whyNotOf: (person: GroupPerson, target: string) => {
      const why = person.not_movable ? t(`paySettings.people.why.${person.not_movable}`, { group: groupOf(target) }) : null;
      return [nextMoveOf(person), why].filter(Boolean).join(' ') || null;
    },
  };
}

export function PeopleSearch({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="relative min-w-0 grow basis-52 sm:max-w-67">
      <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
      <Input type="search" className="ps-10" aria-label={t('groups.place.search')} placeholder={t('paySettings.people.search')} value={value} onChange={(event) => onChange(event.target.value)} />
    </div>
  );
}

/** How much of a list that is read a page at a time is shown. */
export function PeopleShown({ list: { people, total } }: { list: MemberPages }) {
  const { t } = usePayrollTranslation();
  return (
    <p role="status" className="text-sm text-muted-foreground">
      {t('paySettings.people.shownOf', { n: people.length, total })}
    </p>
  );
}

/** Under the list: the way to the rest. */
export function MorePeople({ list: { more } }: { list: MemberPages }) {
  const { t } = usePayrollTranslation();
  if (!more) return null;
  return (
    <div className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
      <p role="status" className="empty:hidden">
        {more.state === 'failed' ? t('paySettings.people.moreFailed') : null}
      </p>
      <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={more.state === 'loading' || undefined} onClick={more.show}>
        {t(more.state === 'loading' ? 'paySettings.people.loadingMore' : 'paySettings.people.showMore')}
      </Button>
    </div>
  );
}

/** Who is chosen and does not stand in the list on screen: filtered out, searched past, or on a page that is not read. */
export const awayFrom = ({ state, people }: MemberPages, chosen: readonly GroupPerson[]): GroupPerson[] => {
  if (state.status !== 'ready') return [];
  const here = new Set(people.map(({ employee }) => employee.id));
  return chosen.filter(({ employee }) => !here.has(employee.id));
};

/** They go with the others, so it is said how many they are, with the way to leave them out. */
export function ChosenAway({ away, disabled, onClear }: { away: readonly GroupPerson[]; disabled?: boolean; onClear: (people: readonly GroupPerson[]) => void }) {
  const { t } = usePayrollTranslation();
  if (away.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-warning-fg">
      <p role="status">{t('paySettings.people.away', { n: away.length })}</p>
      <Button type="button" variant="outline" size="sm" className="max-md:h-11" disabled={disabled} onClick={() => onClear(away)}>
        {t('paySettings.people.clearAway')}
      </Button>
    </div>
  );
}
