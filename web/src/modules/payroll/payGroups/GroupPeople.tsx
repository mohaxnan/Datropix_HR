import { ArrowRightLeftIcon, BanknoteIcon, DeleteIcon, IdCardIcon, PlusIcon } from 'lucide-react';
import { Suspense, lazy, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, TableRegion } from '@/modules/approvals/approvalsUi';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { SettingsCard } from '../paySettings/SettingsHead';
import { isMonth } from '../paths';
import { isOpenRun } from '../entryMonth';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { MoveCutoffs } from './MoveCutoffs';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { PeopleFilter } from './PeopleFilter';
import { PeoplePicker } from './PeoplePicker';
import { ChosenAway, MorePeople, PeopleSearch, PeopleShown, PersonCell, awayFrom, cellClasses, headClasses, usePersonWords } from './peopleUi';
import { PlacingResults, usePlacing } from './placing';
import { SavedMovesQuestion, type Seen, useSavedMoves } from './savedMoves';
import { type GroupPerson, type MemberPages, latestOf, useMemberPages } from './useMemberPages';

const EditSalary = lazy(() => import('../run/salary/EditSalary').then((module) => ({ default: module.EditSalary })));

/** The second part: whom the group pays in a month, the one it runs next to begin with. Adding and removing count from a month on. */
export function GroupPeople({ group, groups, runs, entity, onOpen, onPlaced }: { group: PayGroup; groups: readonly PayGroup[]; /** Those of this group. */ runs: readonly PayrollRun[]; entity: string; /** A panel opens. */ onOpen: () => void; onPlaced: (message: string, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const [month, setMonth] = useState<string>();
  const list = useMemberPages(group.id, { month, who: 'MEMBERS' });
  const [adding, setAdding] = useState(false);
  const [leaving, setLeaving] = useState<{ people: readonly GroupPerson[]; listed: string; targets: readonly PayGroup[] } | null>(null);
  /** With the month they were seen in: another month is another list. */
  const [chosen, setChosen] = useState<{ month: string | null; people: ReadonlyMap<string, GroupPerson> }>({ month: null, people: new Map() });
  const picked: ReadonlyMap<string, GroupPerson> = chosen.month === list.month ? chosen.people : new Map();
  const [none, setNone] = useState(false);
  // Moving somebody, and the list of who could be moved, need the right of the company: no role of a group gives it.
  const { can } = usePermissions();
  const mayManage = can(PERMISSION.payrollRunManage);
  // Who leaves and when is told to them alone, so nobody else may ask for a month after the one the group runs next (q1048-1).
  const knowsLater = mayManage || can(PERMISSION.employeeRead);
  /** The month the group runs next: what the server answered to the request that named none. */
  const [running, setRunning] = useState<string | null>(null);
  if (month === undefined && list.month !== null && list.month !== running) setRunning(list.month);
  // The drawer of the run says what a new salary does to the open month; without an open run it is changed in his file.
  const open = runs.find((run) => run.month === list.month && !run.is_trial && isOpenRun(run)) ?? null;
  const maySalary = can(PERMISSION.employeeWrite) && can(PERMISSION.payrollRunRead);
  const [salaryOf, setSalaryOf] = useState<GroupPerson | null>(null);
  const others = groups.filter((one) => one.id !== group.id && one.legal_entity_id === group.legal_entity_id && one.active);
  // A member is asked about for the main group, also when it is turned off.
  const main = groups.find((one) => one.is_default && one.legal_entity_id === group.legal_entity_id)?.id ?? '';
  const home = others.find((one) => one.is_default) ?? null;
  const mayMove = mayManage && others.length > 0;
  const { nameOf } = usePersonWords(groups);
  const last = runs.reduce((latest, run) => (run.month > latest ? run.month : latest), '');

  /** Whoever is chosen goes to one of these groups. */
  function leave(targets: readonly PayGroup[]) {
    if (picked.size === 0) {
      setNone(true);
      return;
    }
    onOpen();
    setLeaving({ people: [...picked.values()], listed: list.month!, targets });
    setChosen({ month: null, people: new Map() });
  }

  function placed(message: string, complete: boolean) {
    setAdding(false);
    setLeaving(null);
    list.reload();
    onPlaced(message, complete);
  }

  return (
    <SettingsCard
      id="pay-group-people"
      title={t('paySettings.part.people')}
      about={list.month ? t(list.searched ? 'paySettings.people.found' : 'paySettings.people.count', { n: list.total, month: monthLabel(list.month) }) : undefined}
      action={
        mayManage && group.active ? (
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
      <MembersTable
        list={list}
        groups={groups}
        month={month ?? list.month ?? ''}
        main={main}
        last={knowsLater ? null : (running ?? '')}
        onMonth={setMonth}
        legalEntityId={group.legal_entity_id}
        picked={picked}
        onPick={
          mayMove
            ? (people) => {
                setNone(false);
                setChosen({ month: list.month, people });
              }
            : null
        }
        // For the members of the default group the server says no month: it depends on the group they go to.
        anyone={group.is_default}
        none={none}
        mayFile={can(PERMISSION.employeeRead)}
        salary={!maySalary ? null : open ? (person) => { onOpen(); setSalaryOf(person); } : 'file'}
        // Out of a group is into the default one of the legal entity; out of that one only into another group.
        onRemove={mayManage && home ? () => leave([home]) : null}
        onMove={mayMove ? () => leave(others) : null}
      />
      {group.is_default ? <p className="text-sm text-muted-foreground">{t('paySettings.people.defaultHint')}</p> : null}
      {salaryOf && open ? (
        <Suspense fallback={null}>
          <EditSalary
            person={{ id: salaryOf.employee.id, name: nameOf(salaryOf), code: salaryOf.employee.employee_code, job: null }}
            run={open}
            onClose={(unsure) => {
              setSalaryOf(null);
              if (unsure) list.reload();
            }}
            onSaved={(message) => {
              setSalaryOf(null);
              onPlaced(message, true);
            }}
            onStale={list.reload}
          />
        </Suspense>
      ) : null}
      {adding ? <PeoplePicker group={group} groups={groups} entity={entity} onClose={() => setAdding(false)} onPlaced={placed} /> : null}
      {leaving ? <LeaveDialog {...leaving} from={group} groups={groups} after={last ? shiftMonth(last, 1) : ''} onClose={() => setLeaving(null)} onPlaced={placed} /> : null}
    </SettingsCard>
  );
}

function MembersTable({
  list,
  groups,
  month,
  main,
  last,
  onMonth,
  legalEntityId,
  picked,
  onPick,
  anyone,
  none,
  mayFile,
  salary,
  onRemove,
  onMove,
}: {
  list: MemberPages;
  groups: readonly PayGroup[];
  /** '' until it is known. */
  month: string;
  /** The main group: why somebody cannot be moved is about a move to it. */
  main: string;
  /** The last month this reader may ask for; null = any, '' = not known yet. */
  last: string | null;
  onMonth: (month: string) => void;
  legalEntityId: string;
  picked: ReadonlyMap<string, GroupPerson>;
  /** null = nobody is chosen here. */
  onPick: ((people: ReadonlyMap<string, GroupPerson>) => void) | null;
  /** Everybody can be chosen; else only whom the server names a month for. */
  anyone: boolean;
  /** Something was asked for with nobody chosen. */
  none: boolean;
  /** His file may be opened. */
  mayFile: boolean;
  /** Opens the drawer over the page; 'file' = the pay in his file; null = no right. */
  salary: ((person: GroupPerson) => void) | 'file' | null;
  onRemove: (() => void) | null;
  onMove: (() => void) | null;
}) {
  const { t } = usePayrollTranslation();
  const { nameOf, unitOf, labelOf, nextMoveOf, whyNotOf } = usePersonWords(groups);
  const { state, people } = list;
  const monthLabel = useMonthLabel();
  /** A month was asked for that this reader may not see. */
  const [tooLate, setTooLate] = useState(false);
  const chosen = [...picked.values()];
  const toFile = salary === 'file' && mayFile;
  const acts = mayFile || typeof salary === 'function';
  const isFixed = (person: GroupPerson) => onPick !== null && !anyone && person.movable_from === null;
  const movable = people.filter((person) => !isFixed(person));

  function choose(some: readonly GroupPerson[], on: boolean) {
    const next = new Map(picked);
    for (const person of some) {
      if (on) next.set(person.employee.id, person);
      else next.delete(person.employee.id);
    }
    onPick?.(next);
  }

  return (
    <>
      <div className="flex flex-wrap items-center gap-2.5">
        <PeopleSearch value={list.typed} onChange={list.setTyped} />
        <Input
          type="month"
          className="w-auto grow basis-36 sm:max-w-48"
          aria-label={t('paySettings.people.month')}
          value={month}
          max={last || undefined}
          disabled={last === ''}
          onChange={({ target: { value } }) => {
            // An emptied field is no month to ask for.
            if (!isMonth(value)) return;
            const late = last !== null && value > last;
            setTooLate(late);
            if (!late) onMonth(value);
          }}
        />
        <PeopleFilter legalEntityId={legalEntityId} filters={list.filters} onFilters={list.setFilters}>
          {onRemove ? (
            <Button
              type="button"
              variant="ghost"
              className="max-md:h-11"
              aria-haspopup="dialog"
              onClick={onRemove}
            >
              <DeleteIcon className="ltr:-scale-x-100" aria-hidden="true" />
              {t('paySettings.people.remove')}
              {picked.size > 0 ? <bdi className="tabular-nums">({picked.size})</bdi> : null}
            </Button>
          ) : null}
        </PeopleFilter>
      </div>
      {tooLate && last ? (
        <InlineMessage tone="info" role="status">
          {t('paySettings.people.lastMonth', { month: monthLabel(last) })}
        </InlineMessage>
      ) : null}
      {none ? (
        <InlineMessage tone="danger" role="alert">
          {t('paySettings.people.noneChosen')}
        </InlineMessage>
      ) : null}
      {onPick && (people.length > 0 || chosen.length > 0) ? (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-input bg-muted px-3.5 py-2 text-sm">
          <p role="status" className={chosen.length > 0 ? 'font-semibold' : 'text-muted-foreground'}>
            {/* Of a search or a filter the total is that of who matches, not of the group. */}
            {chosen.length === 0
              ? t('paySettings.people.shownOf', { n: people.length, total: list.total })
              : t(list.searched || state.status !== 'ready' ? 'paySettings.people.chosen' : 'paySettings.people.chosenOf', { n: chosen.length, total: list.total })}
          </p>
          <ChosenAway away={awayFrom(list, chosen)} onClear={(people) => choose(people, false)} />
          <div className="ms-auto flex flex-wrap items-center gap-2">
            {chosen.length > 0 ? (
              <Button type="button" variant="ghost" size="sm" className="max-md:h-11" onClick={() => onPick(new Map())}>
                {t('paySettings.people.clearChosen')}
              </Button>
            ) : null}
            {onMove ? (
              <Button type="button" variant="outline" size="sm" className="max-md:h-11" aria-haspopup="dialog" onClick={onMove}>
                <ArrowRightLeftIcon aria-hidden="true" />
                {t('paySettings.people.move')}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={list.reload} headingLevel={3} />
      ) : people.length === 0 ? (
        <p role="status" className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">
          {t(list.filtered ? 'paySettings.people.noMatchFilter' : list.searched ? 'paySettings.people.noMatch' : 'paySettings.people.nobody')}
        </p>
      ) : (
        <>
          {/* With nobody chosen the line above the list says it. */}
          {onPick && chosen.length === 0 ? null : <PeopleShown list={list} />}
          <TableRegion label={t('paySettings.part.people')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('paySettings.part.people')}</caption>
              <thead className="bg-table-head">
                <tr>
                  {onPick ? (
                    <th scope="col" className="w-12 px-3.5 text-start">
                      <input
                        type="checkbox"
                        className="block size-4 accent-primary"
                        aria-label={t('paySettings.people.chooseAll')}
                        disabled={movable.length === 0}
                        checked={movable.length > 0 && movable.every(({ employee }) => picked.has(employee.id))}
                        onChange={(event) => choose(movable, event.target.checked)}
                      />
                    </th>
                  ) : null}
                  <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                  <th scope="col" className={headClasses}>{t('paySettings.people.unit')}</th>
                  {acts ? (
                    <th scope="col" className="w-24">
                      <span className="sr-only">{t('paySettings.people.actions')}</span>
                    </th>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {people.map((person) => {
                  const fixed = isFixed(person);
                  const note = fixed ? (whyNotOf(person, main) ?? t('paySettings.people.fixed')) : nextMoveOf(person);
                  return (
                    <tr key={person.employee.id} className="border-t border-border">
                      {onPick ? (
                        <td className={cellClasses}>
                          <input
                            type="checkbox"
                            className="block size-4 accent-primary disabled:opacity-50"
                            aria-label={labelOf(person)}
                            aria-describedby={note ? `note-${person.employee.id}` : undefined}
                            disabled={fixed}
                            checked={picked.has(person.employee.id)}
                            onChange={(event) => choose([person], event.target.checked)}
                          />
                        </td>
                      ) : null}
                      <PersonCell name={nameOf(person)} code={person.employee.employee_code} note={note} noteId={`note-${person.employee.id}`} />
                      <td className={cellClasses}>{unitOf(person) || '—'}</td>
                      {acts ? (
                        <td className="pe-2 text-end whitespace-nowrap">
                          {mayFile ? (
                            <Button asChild size="icon" variant="ghost" className="max-md:size-11">
                              <Link href={PEOPLE_PATHS.employee(person.employee.id)} aria-label={t('paySettings.people.profile', { name: nameOf(person) })} title={t('paySettings.people.profile', { name: nameOf(person) })}>
                                <IdCardIcon aria-hidden="true" />
                              </Link>
                            </Button>
                          ) : null}
                          {typeof salary === 'function' ? (
                            <Button type="button" size="icon" variant="ghost" className="max-md:size-11" aria-haspopup="dialog" aria-label={t('paySettings.people.salary', { name: nameOf(person) })} title={t('paySettings.people.salary', { name: nameOf(person) })} onClick={() => salary(person)}>
                              <BanknoteIcon aria-hidden="true" />
                            </Button>
                          ) : toFile ? (
                            <Button asChild size="icon" variant="ghost" className="max-md:size-11">
                              <Link href={PEOPLE_PATHS.employeePay(person.employee.id)} aria-label={t('paySettings.people.salary', { name: nameOf(person) })} title={t('paySettings.people.salary', { name: nameOf(person) })}>
                                <BanknoteIcon aria-hidden="true" />
                              </Link>
                            </Button>
                          ) : null}
                        </td>
                      ) : null}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
          <MorePeople list={list} />
        </>
      )}
    </>
  );
}

/** Out of the group from a month on, into the one of `targets` that is chosen; the default group alone means they are removed from this one. */
export function LeaveDialog({ people, listed, targets, from, groups, after, onClose, onPlaced }: { people: readonly GroupPerson[]; /** The month they were seen in. */ listed: string; targets: readonly PayGroup[]; from: PayGroup; groups: readonly PayGroup[]; /** The first month this group has no run of; '' = it has none. */ after: string; onClose: () => void; onPlaced: (message: string, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const only = targets.length === 1 && targets[0]!.is_default ? targets[0]! : null;
  const [wanted, setWanted] = useState(only?.id ?? '');
  const target = targets.find(({ id }) => id === wanted) ?? null;
  const placing = usePlacing(target ?? targets[0]!);
  const [left, setLeft] = useState<readonly Seen[]>(() => people.map((person) => ({ person, listed })));
  const [round, setRound] = useState(0);
  // No run of this group covers it, and the default group takes them then; whether another one does, the server says.
  const known = latestOf(people, listed);
  const first = after > known ? after : known;
  const [month, setMonth] = useState(first);
  const [errors, setErrors] = useState<{ month?: string; target?: string; people?: string }>({});
  const moves = useSavedMoves({ groupId: from.id, first: 'MEMBERS', seen: left, month, target: target?.id ?? null, leaving: { group: from.id, listed }, groups, round });
  const held = new Set(moves.confirmed ? [] : moves.held.map(({ id }) => id));
  const { labelOf } = usePersonWords(groups);
  const going = left.filter(({ person }) => !held.has(person.employee.id));

  function close() {
    const done = placing.summary();
    if (done) onPlaced([done.message, moves.leftOut].filter(Boolean).join('\n'), done.complete && !moves.leftOut);
    else onClose();
  }

  async function submit() {
    const next = { month: isMonth(month) ? undefined : t('groups.place.err.monthRequired'), target: target ? undefined : t('paySettings.people.targetRequired') };
    setErrors(next);
    if (next.month || next.target) return true;
    // Not known yet who has a saved move: the question stands in the dialog.
    if (!moves.ready) return false;
    if (moves.people.length === 0) {
      setErrors({ people: t('paySettings.people.saved.nobodyLeft') });
      return false;
    }
    const { leftOut } = moves;
    const { rest, summary } = await placing.place(moves.people, month);
    if (rest.length === 0 && summary) {
      onPlaced([summary.message, leftOut].filter(Boolean).join('\n'), summary.complete && !leftOut);
      return false;
    }
    const stay = new Set([...rest.map(({ id }) => id), ...held]);
    setLeft(left.filter(({ person }) => stay.has(person.employee.id)).map(({ person }) => ({ person, listed: '' })));
    setRound((before) => before + 1);
    return false;
  }

  return (
    <FormDialog
      title={t(only ? 'paySettings.people.removeTitle' : 'paySettings.people.moveTitle', { group: groupName(from) })}
      description={only ? t('paySettings.people.removeAbout', { home: groupName(only) }) : t('paySettings.people.moveAbout')}
      saving={placing.progress !== null}
      savingLabel={placing.progress ? t('paySettings.people.placing', { at: placing.progress.at, of: placing.progress.of }) : undefined}
      failure={placing.failure}
      hasErrors={!!errors.month || !!errors.target}
      onClose={close}
      onSubmit={submit}
      submitLabel={t(only ? 'paySettings.people.remove' : 'paySettings.people.moveSubmit')}
      dismissLabel={placing.results.length > 0 ? t('common.close') : undefined}
    >
      <PlacingResults results={placing.results} groupOff={placing.groupOff} />
      {errors.people ? (
        <InlineMessage tone="danger" role="alert">
          {errors.people}
        </InlineMessage>
      ) : null}
      <ul aria-label={t(only ? 'paySettings.people.removeList' : 'paySettings.people.moveList')} className="max-h-48 list-disc overflow-y-auto rounded-input bg-muted py-3 ps-8 pe-3 text-sm empty:hidden">
        {going.map(({ person }) => {
          const note = moves.notes.get(person.employee.id);
          return (
            <li key={person.employee.id}>
              <bdi>{labelOf(person)}</bdi>
              {note ? <span className="block text-xs text-warning-fg">{note}</span> : null}
            </li>
          );
        })}
      </ul>
      {only ? null : (
        <Field label={t('paySettings.people.target')} required error={errors.target}>
          {(control) => (
            <Select
              {...control}
              value={wanted}
              // What became of each person is about one group.
              disabled={placing.results.length > 0}
              onChange={(event) => {
                setWanted(event.target.value);
                setErrors((before) => ({ ...before, target: undefined, people: undefined }));
              }}
            >
              <option value="">{t('paySettings.people.targetChoose')}</option>
              {targets.map((one) => (
                <option key={one.id} value={one.id}>
                  {groupName(one)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('groups.place.month')} required hint={t(only && first > listed ? 'paySettings.people.removeFrom' : 'paySettings.people.monthHint', { month: monthLabel(first) })} error={errors.month}>
        {(control) => (
          <Input
            {...control}
            type="month"
            value={month}
            onChange={(event) => {
              setMonth(event.target.value);
              setErrors((before) => ({ ...before, month: undefined, people: undefined }));
            }}
          />
        )}
      </Field>
      {target ? <MoveCutoffs groups={[from, target]} /> : null}
      <SavedMovesQuestion moves={moves} month={month} disabled={placing.progress !== null} />
    </FormDialog>
  );
}
