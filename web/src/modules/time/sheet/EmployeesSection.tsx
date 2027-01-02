import { SearchXIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { LoadMore, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { useIsWide } from '../scheduleUi';
import { formatDuration } from '../timeModel';
import { timeTdClasses, timeThClasses } from '../timeUi';
import { SearchAndUnit, type UnitOption, useTyped } from './ItemsSection';
import { type EmployeeQuery, sheetApi } from './sheetApi';
import type { SheetEmployee, SheetEmployeeState, SheetTotals } from './sheetTypes';
import { PersonStateBadge, useFollowChanges, useSheet, useSheetList, useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

const STATES: readonly SheetEmployeeState[] = ['NEEDS_DECISION', 'CLEAR', 'EXCLUDED'];

/** The numbers of the table (spec §4), in its order. Overtime reads `H:MM`. */
const COLUMNS = [
  ['scheduled', 'scheduled_days'],
  ['present', 'present_days'],
  ['absent', 'absent_days'],
  ['leave', 'leave_days'],
  ['late', 'late_minutes'],
  ['early', 'early_leave_minutes'],
  ['short', 'short_minutes'],
  ['overtime', 'overtime_accepted_minutes'],
] as const satisfies ReadonlyArray<readonly [string, keyof SheetTotals]>;

function valueOf(totals: SheetTotals, field: (typeof COLUMNS)[number][1]): string {
  return field === 'overtime_accepted_minutes' ? formatDuration(totals[field]) : String(totals[field]);
}

/** Only his own employment days count when he joined or left inside the month. */
function Employed({ person }: { person: SheetEmployee }) {
  const { t } = useSheetTranslation();
  const dates = useDateFormatters();
  const parts = [
    ...(person.employed_from ? [t('people.from', { date: dates.civil(person.employed_from) })] : []),
    ...(person.employed_to ? [t('people.to', { date: dates.civil(person.employed_to) })] : []),
  ];
  return parts.length > 0 ? <span className="block text-xs text-muted-foreground">{parts.join(' · ')}</span> : null;
}

function OpenPerson({ person }: { person: SheetEmployee }) {
  const { t } = useSheetTranslation();
  const { openPerson } = useSheet();
  const text = useSheetText();
  return (
    <>
      <Button
        type="button"
        variant="link"
        className="h-auto whitespace-normal px-0 text-start font-semibold"
        aria-label={t('people.open', { name: text.name(person.employee) })}
        onClick={() => openPerson(person.employee)}
      >
        {text.name(person.employee)}
      </Button>
      <span className="block text-xs text-muted-foreground">
        <Ltr>{person.employee.employee_code}</Ltr>
      </span>
      <Employed person={person} />
    </>
  );
}

/** «كل الموظفين»: everyone on the sheet with his totals; a name opens his month in the side panel. */
export function EmployeesSection({ units }: { units: readonly UnitOption[] }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheetKey } = useSheet();
  const wide = useIsWide();
  const search = useTyped();
  const [unit, setUnit] = useState('');
  const [state, setState] = useState<SheetEmployeeState | ''>('');
  const query: EmployeeQuery = { org_unit_id: unit || undefined, state: state || undefined, q: search.query || undefined };
  const list = useSheetList<SheetEmployee>((page) => sheetApi.employees(client, sheetKey, { ...query, ...page }), [
    client,
    sheetKey.entity,
    sheetKey.month,
    sheetKey.group,
    JSON.stringify(query),
  ]);
  useFollowChanges('people', list.refresh);

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <SearchAndUnit typed={search.typed} onType={search.setTyped} unit={unit} onUnit={setUnit} units={units} />
        <Field label={t('filter.state')} className="w-full sm:w-48">
          {(control) => (
            <Select {...control} value={state} onChange={(event) => setState(event.target.value as SheetEmployeeState | '')}>
              <option value="">{t('filter.anyState')}</option>
              {STATES.map((code) => (
                <option key={code} value={code}>
                  {t(`people.filterState.${code}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.state.rows.length === 0 ? (
        <EmptyState
          icon={SearchXIcon}
          title={t('empty.filterTitle')}
          description={t('empty.filter')}
          action={
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setUnit('');
                setState('');
                search.clear();
              }}
            >
              {t('filter.clear')}
            </Button>
          }
        />
      ) : (
        <>
          {wide ? <PeopleTable people={list.state.rows} /> : <PeopleCards people={list.state.rows} />}
          <p className="mt-2 text-xs text-muted-foreground">{t('people.minutesHint')}</p>
          <LoadMore hasMore={list.state.cursor !== null} loading={list.more.busy} failure={list.more.failure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

function PeopleTable({ people }: { people: readonly SheetEmployee[] }) {
  const { t } = useSheetTranslation();
  return (
    <TableRegion label={t('group.people')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('group.people')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={timeThClasses}>{t('people.col.employee')}</th>
            {COLUMNS.map(([label]) => (
              <th key={label} scope="col" className={`${timeThClasses} text-end`}>{t(`people.col.${label}`)}</th>
            ))}
            <th scope="col" className={timeThClasses}>{t('people.col.state')}</th>
          </tr>
        </thead>
        <tbody>
          {people.map((person) => (
            <tr key={person.employee.id} className="border-t border-border">
              <th scope="row" className={timeThClasses}>
                <OpenPerson person={person} />
              </th>
              {COLUMNS.map(([label, field]) => (
                <td key={label} className={`${timeTdClasses} text-end tabular-nums`}>
                  <bdi dir="ltr">{valueOf(person.totals, field)}</bdi>
                </td>
              ))}
              <td className={timeTdClasses}>
                <PersonStateBadge person={person} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** Phone width: one card a person, with only the numbers that are not zero beside his days. */
function PeopleCards({ people }: { people: readonly SheetEmployee[] }) {
  const { t } = useSheetTranslation();
  return (
    <ul className="flex flex-col gap-3" aria-label={t('group.people')}>
      {people.map((person) => (
        <li key={person.employee.id} className="rounded-card border border-border bg-card p-4">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <OpenPerson person={person} />
            </div>
            <PersonStateBadge person={person} />
          </div>
          <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-1 text-sm">
            {COLUMNS.filter(([label, field]) => label === 'scheduled' || label === 'present' || person.totals[field] > 0).map(([label, field]) => (
              <div key={label} className="flex justify-between gap-2">
                <dt className="text-muted-foreground">{t(`people.col.${label}`)}</dt>
                <dd className="tabular-nums">
                  <bdi dir="ltr">{valueOf(person.totals, field)}</bdi>
                </dd>
              </div>
            ))}
          </dl>
        </li>
      ))}
    </ul>
  );
}
