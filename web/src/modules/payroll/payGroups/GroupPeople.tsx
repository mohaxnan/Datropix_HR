import { DeleteIcon, PlusIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { readAllPages } from '@/lib/apiPages';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { normalize } from '@/modules/settings/settingsSearch';
import { useMonthLabel } from '@/modules/time/timeUi';
import { readAllRuns, useGroupPeople } from '../landing/landingData';
import { SettingsCard } from '../paySettings/SettingsHead';
import { isMonth } from '../paths';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { Payslip, PayrollRun } from '../payrollTypes';
import { useAllPayslips } from '../run/payslips';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { PeoplePicker } from './PeoplePicker';
import { PersonCell, cellClasses, headClasses } from './peopleUi';
import { type Person, PlacingResults, usePlacing } from './placing';

/** The first month without a run, or this month when that is later: a run keeps the people of its month, a trial run too (q976-8). */
function firstFreeMonth(runs: readonly PayrollRun[], thisMonth: string): string {
  const after = runs.map((run) => shiftMonth(run.month, 1));
  return [thisMonth, ...after].sort().at(-1)!;
}

/**
 * The second part: the people of the group. The server has no list of them, so the page shows whom the latest
 * calculated run pays, and says which run that is. Adding and removing count from a month on.
 */
export function GroupPeople({ group, groups, runs, entity, onOpen, onPlaced }: { group: PayGroup; groups: readonly PayGroup[]; runs: readonly PayrollRun[]; entity: string; /** A panel opens. */ onOpen: () => void; onPlaced: (message: string, complete: boolean) => void }) {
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

  function placed(message: string, complete: boolean) {
    setAdding(false);
    setRemoving(null);
    recount();
    onPlaced(message, complete);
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
      {removing && home && shown ? <RemoveDialog people={removing} listed={shown.month} from={group} home={home} groups={groups} thisMonth={thisMonth} onClose={() => setRemoving(null)} onPlaced={placed} /> : null}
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

type Elsewhere = ReadonlyMap<string, { group: PayGroup; month: string }>;

/**
 * Who of the list is in a later run of another group: the list is that of the latest calculated run of this one, and a
 * person can have moved since (q976-1). The server has no read of the current group, so a move whose run is not
 * calculated yet cannot be seen here. `runs`: of this group and of the one they go to.
 */
function useWhereNow(from: PayGroup, home: PayGroup, groups: readonly PayGroup[], listed: string) {
  const client = useApiClient();
  return useApiLoad<{ elsewhere: Elsewhere; runs: PayrollRun[] }>(async () => {
    const all = await readAllRuns(client, { legal_entity_id: from.legal_entity_id });
    if (!all.data) return { error: all.error, response: all.response };
    const elsewhere = new Map<string, { group: PayGroup; month: string }>();
    // From the oldest to the newest, so the newest one stays.
    const later = all.data.filter((run) => !run.is_trial && run.calculated_at !== null && run.status !== 'SKIPPED' && run.month > listed && run.pay_group_id !== from.id).sort((a, b) => a.month.localeCompare(b.month));
    for (const run of later) {
      const group = groups.find(({ id }) => id === run.pay_group_id);
      if (!group) continue;
      const slips = await readAllPages<Payslip>((cursor) => payrollApi.listPayslips(client, run.id, { cursor, limit: PAYROLL_MAX_PAGE }));
      if (!slips.data) return { error: slips.error, response: slips.response };
      for (const { employee_id: id } of slips.data) elsewhere.set(id, { group, month: run.month });
    }
    return { data: { elsewhere, runs: all.data.filter((run) => run.pay_group_id === from.id || run.pay_group_id === home.id) }, response: all.response };
  }, [client, from.id, home.id, listed]);
}

interface RemoveProps {
  people: readonly Person[];
  /** The month of the run the names come from. */
  listed: string;
  from: PayGroup;
  home: PayGroup;
  groups: readonly PayGroup[];
  thisMonth: string;
  onClose: () => void;
  onPlaced: (message: string, complete: boolean) => void;
}

/** Out of the group from a month on: the default group of the legal entity pays them then. */
function RemoveDialog(props: RemoveProps) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const { state, reload } = useWhereNow(props.from, props.home, props.groups, props.listed);
  if (state.status === 'ready') return <RemoveForm {...props} {...state.data} />;
  // Nobody is removed before it is known.
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : props.onClose())}>
      <DialogContent closeLabel={t('common.close')} aria-describedby={undefined}>
        <DialogTitle>{t('paySettings.people.removeTitle', { group: groupName(props.from) })}</DialogTitle>
        {state.status === 'failed' ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t('paySettings.people.checkFailed')}</p>
            <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={reload}>
              {t('landing.retry')}
            </Button>
          </InlineMessage>
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            {t('paySettings.people.checking')}
          </p>
        )}
      </DialogContent>
    </Dialog>
  );
}

function RemoveForm({ people, listed, from, home, groups, thisMonth, elsewhere, runs, onClose, onPlaced }: RemoveProps & { elsewhere: Elsewhere; runs: readonly PayrollRun[] }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const placing = usePlacing(home, { from, groups });
  const [left, setLeft] = useState(() => people.filter(({ id }) => !elsewhere.has(id)));
  const [month, setMonth] = useState(() => firstFreeMonth(runs, thisMonth));
  const [wrong, setWrong] = useState(false);
  const gone = new Map<string, { group: PayGroup; month: string; names: string[] }>();
  for (const { id, label } of people) {
    const now = elsewhere.get(id);
    if (!now) continue;
    const key = `${now.group.id} ${now.month}`;
    gone.set(key, { ...now, names: [...(gone.get(key)?.names ?? []), label] });
  }

  function close() {
    const done = placing.summary();
    if (done) onPlaced(done.message, done.complete);
    else onClose();
  }

  async function submit() {
    if (left.length === 0) {
      close();
      return false;
    }
    if (!isMonth(month)) {
      setWrong(true);
      return true;
    }
    const { rest, summary } = await placing.place(left, month);
    if (rest.length === 0 && summary) onPlaced(summary.message, summary.complete);
    else setLeft(rest);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.people.removeTitle', { group: groupName(from) })}
      description={left.length > 0 ? t('paySettings.people.removeAbout', { home: groupName(home) }) : t('paySettings.people.nobodyLeft')}
      saving={placing.progress !== null}
      savingLabel={placing.progress ? t('paySettings.people.placing', { at: placing.progress.at, of: placing.progress.of }) : undefined}
      failure={placing.failure}
      hasErrors={wrong}
      onClose={close}
      onSubmit={submit}
      submitLabel={t(left.length > 0 ? 'paySettings.people.remove' : 'common.close')}
      dismissLabel={placing.results.length > 0 ? t('common.close') : undefined}
    >
      <PlacingResults results={placing.results} groupOff={placing.groupOff} />
      {[...gone].map(([key, { group, month: at, names }]) => (
        <InlineMessage key={key} tone="warning">
          {t('paySettings.people.elsewhere', { other: groupName(group), month: monthLabel(at), names: names.join(t('paySettings.people.separator')) })}
        </InlineMessage>
      ))}
      {left.length > 0 ? (
        <>
          <ul aria-label={t('paySettings.people.removeList')} className="max-h-48 list-disc overflow-y-auto rounded-input bg-muted py-3 ps-8 pe-3 text-sm">
            {left.map(({ id, label }) => (
              <li key={id}>
                <bdi>{label}</bdi>
              </li>
            ))}
          </ul>
          <p className="text-sm">{t('paySettings.people.mayBeElsewhere', { month: monthLabel(listed) })}</p>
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
        </>
      ) : null}
    </FormDialog>
  );
}
