import { DeleteIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { SettingsCard } from '../paySettings/SettingsHead';
import { isMonth } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { PeoplePicker } from './PeoplePicker';
import { MorePeople, PeopleSearch, PersonCell, cellClasses, headClasses, usePersonWords } from './peopleUi';
import { PlacingResults, usePlacing } from './placing';
import { type GroupPerson, type MemberPages, groupIn, latestOf, useMemberPages } from './useMemberPages';

/** The second part: whom the group pays in a month, the one it runs next to begin with. Adding and removing count from a month on. */
export function GroupPeople({ group, groups, entity, onOpen, onPlaced }: { group: PayGroup; groups: readonly PayGroup[]; entity: string; /** A panel opens. */ onOpen: () => void; onPlaced: (message: string, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const [month, setMonth] = useState<string>();
  const list = useMemberPages(group.id, { month, who: 'MEMBERS' });
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<{ people: readonly GroupPerson[]; listed: string } | null>(null);
  // Moving somebody, and the list of who could be moved, need the right of the company: no role of a group gives it.
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  const home = groups.find((one) => one.is_default && one.legal_entity_id === group.legal_entity_id) ?? null;

  function placed(message: string, complete: boolean) {
    setAdding(false);
    setRemoving(null);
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
        onMonth={setMonth}
        onRemove={
          // Out of a group is into the default one of the legal entity; out of that one only into another group.
          mayManage && home && !group.is_default
            ? (people) => {
                onOpen();
                setRemoving({ people, listed: list.month! });
              }
            : null
        }
      />
      {group.is_default ? <p className="text-sm text-muted-foreground">{t('paySettings.people.defaultHint')}</p> : null}
      {adding ? <PeoplePicker group={group} groups={groups} entity={entity} onClose={() => setAdding(false)} onPlaced={placed} /> : null}
      {removing && home ? <RemoveDialog {...removing} from={group} home={home} onClose={() => setRemoving(null)} onPlaced={placed} /> : null}
    </SettingsCard>
  );
}

function MembersTable({ list, groups, month, onMonth, onRemove }: { list: MemberPages; groups: readonly PayGroup[]; /** '' until it is known. */ month: string; onMonth: (month: string) => void; onRemove: ((people: readonly GroupPerson[]) => void) | null }) {
  const { t } = usePayrollTranslation();
  const { nameOf, unitOf, labelOf, nextMoveOf } = usePersonWords(groups);
  /** With the month they were seen in: another month is another list. */
  const [chosen, setChosen] = useState<{ month: string | null; people: ReadonlyMap<string, GroupPerson> }>({ month: null, people: new Map() });
  const [none, setNone] = useState(false);
  const { state, people } = list;
  const picked: ReadonlyMap<string, GroupPerson> = chosen.month === list.month ? chosen.people : new Map();
  const movable = people.filter(({ movable_from: from }) => from !== null);

  function choose(some: readonly GroupPerson[], on: boolean) {
    setNone(false);
    const next = new Map(picked);
    for (const person of some) {
      if (on) next.set(person.employee.id, person);
      else next.delete(person.employee.id);
    }
    setChosen({ month: list.month, people: next });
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
          onChange={(event) => {
            // An emptied field is no month to ask for.
            if (isMonth(event.target.value)) onMonth(event.target.value);
          }}
        />
        {onRemove ? (
          <Button
            type="button"
            variant="ghost"
            className="ms-auto max-md:h-11"
            onClick={() => {
              if (picked.size === 0) setNone(true);
              else {
                onRemove([...picked.values()]);
                setChosen({ month: null, people: new Map() });
              }
            }}
          >
            <DeleteIcon className="ltr:-scale-x-100" aria-hidden="true" />
            {t('paySettings.people.remove')}
            {picked.size > 0 ? <bdi className="tabular-nums">({picked.size})</bdi> : null}
          </Button>
        ) : null}
      </div>
      {none ? (
        <InlineMessage tone="danger" role="alert">
          {t('paySettings.people.noneChosen')}
        </InlineMessage>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={list.reload} headingLevel={3} />
      ) : people.length === 0 ? (
        <p role="status" className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">
          {t(list.searched ? 'paySettings.people.noMatch' : 'paySettings.people.nobody')}
        </p>
      ) : (
        <>
          <TableRegion label={t('paySettings.part.people')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('paySettings.part.people')}</caption>
              <thead className="bg-table-head">
                <tr>
                  {onRemove ? (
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
                </tr>
              </thead>
              <tbody>
                {people.map((person) => {
                  const next = nextMoveOf(person);
                  const fixed = onRemove !== null && person.movable_from === null;
                  return (
                    <tr key={person.employee.id} className="border-t border-border">
                      {onRemove ? (
                        <td className={cellClasses}>
                          <input
                            type="checkbox"
                            className="block size-4 accent-primary disabled:opacity-50"
                            aria-label={labelOf(person)}
                            aria-describedby={next || fixed ? `note-${person.employee.id}` : undefined}
                            disabled={fixed}
                            checked={picked.has(person.employee.id)}
                            onChange={(event) => choose([person], event.target.checked)}
                          />
                        </td>
                      ) : null}
                      <PersonCell name={nameOf(person)} code={person.employee.employee_code} note={next ?? (fixed ? t('paySettings.people.fixed') : null)} noteId={`note-${person.employee.id}`} />
                      <td className={cellClasses}>{unitOf(person) || '—'}</td>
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

/** Out of the group from a month on: the default group of the legal entity pays them then. */
function RemoveDialog({ people, listed, from, home, onClose, onPlaced }: { people: readonly GroupPerson[]; /** The month they were seen in. */ listed: string; from: PayGroup; home: PayGroup; onClose: () => void; onPlaced: (message: string, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const { labelOf } = usePersonWords([]);
  const placing = usePlacing(home);
  const [left, setLeft] = useState(people);
  const first = latestOf(people, listed);
  const [month, setMonth] = useState(first);
  const [wrong, setWrong] = useState(false);

  function close() {
    const done = placing.summary();
    if (done) onPlaced(done.message, done.complete);
    else onClose();
  }

  async function submit() {
    if (!isMonth(month)) {
      setWrong(true);
      return true;
    }
    const { rest, summary } = await placing.place(left.map((person) => ({ id: person.employee.id, label: labelOf(person), expected: groupIn(person, listed, month) })), month);
    if (rest.length === 0 && summary) onPlaced(summary.message, summary.complete);
    else setLeft(left.filter(({ employee }) => rest.some(({ id }) => id === employee.id)));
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
        {left.map((person) => (
          <li key={person.employee.id}>
            <bdi>{labelOf(person)}</bdi>
          </li>
        ))}
      </ul>
      <Field label={t('groups.place.month')} required hint={t(first > listed ? 'paySettings.people.removeFrom' : 'paySettings.people.monthHint', { month: monthLabel(first) })} error={wrong ? t('groups.place.err.monthRequired') : undefined}>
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
