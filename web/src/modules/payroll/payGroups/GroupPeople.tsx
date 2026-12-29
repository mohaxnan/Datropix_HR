import { DeleteIcon, PlusIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { normalize } from '@/modules/settings/settingsSearch';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useGroupPeople } from '../landing/landingData';
import { SettingsCard } from '../paySettings/SettingsHead';
import { isMonth } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { useAllPayslips } from '../run/payslips';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { PeoplePicker } from './PeoplePicker';
import { PersonCell, cellClasses, headClasses } from './peopleUi';
import { type Person, PlacingResults, usePlacing } from './placing';

/** The first month without a run of the group, or this month when that is later: a run keeps the people of its month. */
function firstFreeMonth(runs: readonly PayrollRun[], thisMonth: string): string {
  const after = runs.filter((run) => !run.is_trial).map((run) => shiftMonth(run.month, 1));
  return [thisMonth, ...after].sort().at(-1)!;
}

/**
 * The second part: the people of the group. The server has no list of them, so the page shows whom the latest
 * calculated run pays, and says which run that is. Adding and removing count from a month on.
 */
export function GroupPeople({ group, groups, runs, entity, onOpen, onPlaced }: { group: PayGroup; groups: readonly PayGroup[]; runs: readonly PayrollRun[]; entity: string; /** A panel opens. */ onOpen: () => void; onPlaced: (message: string) => void }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const monthLabel = useMonthLabel();
  const thisMonth = monthOf(useTodayCivilDate());
  const { people: counts, reload: recount } = useGroupPeople(thisMonth);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<readonly Person[] | null>(null);
  const mayManage = can(PERMISSION.payrollRunManage);
  // Adding somebody means choosing him from the employee list.
  const mayAdd = mayManage && can(PERMISSION.employeeRead) && group.active;
  const home = groups.find((one) => one.is_default && one.legal_entity_id === group.legal_entity_id) ?? null;
  const count = counts?.get(group.id);
  const month = firstFreeMonth(runs, thisMonth);
  const shown = runs.filter((run) => !run.is_trial && run.calculated_at !== null && run.status !== 'SKIPPED').reduce<PayrollRun | null>((last, run) => (last && last.month >= run.month ? last : run), null);

  function placed(message: string) {
    setAdding(false);
    setRemoving(null);
    recount();
    onPlaced(message);
  }

  return (
    <SettingsCard
      id="pay-group-people"
      title={t('paySettings.part.people')}
      about={count === undefined ? undefined : t('paySettings.people.count', { n: count, month: monthLabel(thisMonth) })}
      action={
        mayAdd ? (
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11"
            aria-haspopup="dialog"
            onClick={() => {
              onOpen();
              setAdding(true);
            }}
          >
            <PlusIcon aria-hidden="true" />
            {t('landing.menu.place')}
          </Button>
        ) : null
      }
    >
      {group.active ? null : <InlineMessage tone="info">{t('groups.offHint')}</InlineMessage>}
      {shown ? (
        <>
          <p className="text-sm text-muted-foreground">{t('paySettings.people.fromRun', { month: monthLabel(shown.month) })}</p>
          <RunPeopleTable
            key={shown.id}
            run={shown}
            onRemove={
              // Out of a group is into the default one of the legal entity; out of that one only into another group.
              mayManage && home && !group.is_default
                ? (people) => {
                    onOpen();
                    setRemoving(people);
                  }
                : null
            }
          />
        </>
      ) : (
        <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('paySettings.people.noRun')}</p>
      )}
      {group.is_default ? <p className="text-sm text-muted-foreground">{t('paySettings.people.defaultHint')}</p> : null}
      {adding ? <PeoplePicker group={group} entity={entity} month={month} onClose={() => setAdding(false)} onPlaced={placed} /> : null}
      {removing && home ? <RemoveDialog people={removing} from={group} home={home} month={month} onClose={() => setRemoving(null)} onPlaced={placed} /> : null}
    </SettingsCard>
  );
}

function RunPeopleTable({ run, onRemove }: { run: PayrollRun; onRemove: ((people: readonly Person[]) => void) | null }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const { state, reload } = useAllPayslips(run.id, run.calculated_at);
  const [query, setQuery] = useState('');
  const [unit, setUnit] = useState('');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [none, setNone] = useState(false);
  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;

  const all = state.data.payslips.map(({ employee_id: id, employee_code: code }) => {
    const person = state.data.people.get(id);
    return {
      id,
      code,
      name: person?.full_name_ar ? pick(person.full_name_ar, person.full_name_en ?? '') : t('common.unknownEmployee'),
      unit: person ? pick(person.org_unit_name_ar ?? '', person.org_unit_name_en ?? '') : '',
    };
  });
  if (all.length === 0) return <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('groups.nobody.title')}</p>;
  const units = [...new Set(all.map((one) => one.unit).filter(Boolean))].sort((a, b) => a.localeCompare(b));
  const wanted = normalize(query);
  const rows = all.filter((one) => (!unit || one.unit === unit) && normalize(`${one.name} ${one.code}`).includes(wanted));
  const allChosen = rows.length > 0 && rows.every(({ id }) => chosen.has(id));

  function choose(ids: readonly string[], on: boolean) {
    setNone(false);
    setChosen((before) => {
      const next = new Set(before);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }

  return (
    <>
      <div className="flex flex-wrap items-center gap-2.5">
        <div className="relative min-w-0 grow basis-52 sm:max-w-67">
          <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
          <Input type="search" className="ps-10" aria-label={t('groups.place.search')} placeholder={t('paySettings.people.search')} value={query} onChange={(event) => setQuery(event.target.value)} />
        </div>
        {units.length > 1 ? (
          <Select className="grow basis-36 sm:max-w-48" aria-label={t('paySettings.people.unit')} value={unit} onChange={(event) => setUnit(event.target.value)}>
            <option value="">{t('paySettings.people.allUnits')}</option>
            {units.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </Select>
        ) : null}
        {onRemove ? (
          <Button
            type="button"
            variant="ghost"
            className="ms-auto max-md:h-11"
            onClick={() => {
              const people = all.filter(({ id }) => chosen.has(id)).map(({ id, name, code }) => ({ id, label: `${name} · ${code}` }));
              if (people.length === 0) setNone(true);
              else onRemove(people);
            }}
          >
            <DeleteIcon className="ltr:-scale-x-100" aria-hidden="true" />
            {t('paySettings.people.remove')}
            {chosen.size > 0 ? <bdi className="tabular-nums">({chosen.size})</bdi> : null}
          </Button>
        ) : null}
      </div>
      {none ? (
        <InlineMessage tone="danger" role="alert">
          {t('paySettings.people.noneChosen')}
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? (
        <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('paySettings.people.noMatch')}</p>
      ) : (
        <TableRegion label={t('paySettings.part.people')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('paySettings.part.people')}</caption>
            <thead className="bg-table-head">
              <tr>
                {onRemove ? (
                  <th scope="col" className="w-12 px-3.5 text-start">
                    <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={allChosen} onChange={(event) => choose(rows.map(({ id }) => id), event.target.checked)} />
                  </th>
                ) : null}
                <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                <th scope="col" className={headClasses}>{t('paySettings.people.unit')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ id, name, code, unit: own }) => (
                <tr key={id} className="border-t border-border">
                  {onRemove ? (
                    <td className={cellClasses}>
                      <input type="checkbox" className="block size-4 accent-primary" aria-label={`${name} · ${code}`} checked={chosen.has(id)} onChange={(event) => choose([id], event.target.checked)} />
                    </td>
                  ) : null}
                  <PersonCell name={name} code={code} />
                  <td className={cellClasses}>{own || '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
    </>
  );
}

/** Out of the group from a month on: the default group of the legal entity pays them then. */
function RemoveDialog({ people, from, home, month: firstMonth, onClose, onPlaced }: { people: readonly Person[]; from: PayGroup; home: PayGroup; month: string; onClose: () => void; onPlaced: (message: string) => void }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const placing = usePlacing(home);
  const [left, setLeft] = useState(people);
  const [month, setMonth] = useState(firstMonth);
  const [wrong, setWrong] = useState(false);

  function close() {
    const done = placing.sentence();
    if (done) onPlaced(done);
    else onClose();
  }

  async function submit() {
    if (!isMonth(month)) {
      setWrong(true);
      return true;
    }
    const outcome = await placing.place(left, month);
    if (outcome.rest.length === 0) onPlaced(placing.sentence(outcome.moved)!);
    else setLeft(outcome.rest);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.people.removeTitle', { group: groupName(from) })}
      description={t('paySettings.people.removeAbout', { home: groupName(home) })}
      saving={placing.progress !== null}
      savingLabel={placing.progress ? t('paySettings.people.placing', { at: placing.progress.at, of: placing.progress.of }) : undefined}
      failure={placing.failure}
      hasErrors={wrong}
      onClose={close}
      onSubmit={submit}
      submitLabel={t('paySettings.people.remove')}
      dismissLabel={placing.results.length > 0 ? t('common.close') : undefined}
    >
      <PlacingResults results={placing.results} groupOff={placing.groupOff} />
      <ul aria-label={t('paySettings.people.removeList')} className="max-h-48 list-disc overflow-y-auto rounded-input bg-muted py-3 ps-8 pe-3 text-sm">
        {left.map(({ id, label }) => (
          <li key={id}>
            <bdi>{label}</bdi>
          </li>
        ))}
      </ul>
      <Field label={t('groups.place.month')} required hint={t('paySettings.people.monthHint')} error={wrong ? t('groups.place.err.monthRequired') : undefined}>
        {(control) => (
          <Input
            {...control}
            type="month"
            value={month}
            onChange={(event) => {
              setMonth(event.target.value);
              setWrong(false);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
