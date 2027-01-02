import { InfoIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isMonth } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { MoveCutoffs } from './MoveCutoffs';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { PeopleFilter } from './PeopleFilter';
import { ChosenAway, MorePeople, PeopleSearch, PeopleShown, PersonCell, awayFrom, cellClasses, headClasses, usePersonWords } from './peopleUi';
import { type Placed, PlacingResults, usePlacing } from './placing';
import { SavedMovesQuestion, type Seen, useSavedMoves } from './savedMoves';
import { type GroupPerson, useMemberPages } from './useMemberPages';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

/**
 * Employees are paid by this group from a month on (T-0250 S1, `placePayGroupMember`): one or several, chosen in a panel.
 * The server says of each from which month he can be moved (`movable_from`); who cannot in the month chosen is shown with
 * the reason. Who was not placed stays chosen.
 */
export function PeoplePicker({
  group,
  groups,
  entity,
  onClose,
  onPlaced,
}: {
  group: PayGroup;
  /** All groups, to name the one that pays somebody now. */
  groups: readonly PayGroup[];
  /** The name of the group's legal entity: only its employees are offered. */
  entity: string;
  onClose: () => void;
  /** Somebody was placed, or it is not known; with what to say, whether everybody was, and who. */
  onPlaced: (message: string, complete: boolean, moved: readonly Placed[]) => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const groupName = useGroupName();
  const { nameOf, unitOf, labelOf, groupOf, nextMoveOf, whyNotOf } = usePersonWords(groups);
  const [opener] = useState(() => document.activeElement);
  /** What the field says; undefined = the month the server proposes. */
  const [typedMonth, setTypedMonth] = useState<string>();
  /** The last month that was one: the list is asked for it. */
  const [asked, setAsked] = useState<string>();
  const list = useMemberPages(group.id, { month: asked, who: 'OTHERS' });
  const month = typedMonth ?? list.month ?? '';
  /** With the month of the list each was seen in. */
  const [chosen, setChosen] = useState<ReadonlyMap<string, Seen>>(new Map());
  const [round, setRound] = useState(0);
  const moves = useSavedMoves({ groupId: group.id, first: 'OTHERS', seen: [...chosen.values()], month, target: group.id, leaving: null, groups, round });
  const [errors, setErrors] = useState<{ people?: string; month?: string }>({});
  const placing = usePlacing(group);
  const saving = placing.progress !== null;
  const topRef = useRef<HTMLDivElement>(null);
  const { state, people: found } = list;
  const free = found.filter(({ movable_from: from }) => from !== null && from === list.month);
  const away = awayFrom(list, [...chosen.values()].map(({ person }) => person));
  const isAway = new Set(away.map(({ employee }) => employee.id));
  /** Who has a saved move is named in the question about it. */
  const held = new Set(moves.confirmed ? [] : moves.held.map(({ id }) => id));
  const going = [...chosen.values()].filter(({ person }) => !held.has(person.employee.id));
  const allChosen = free.length > 0 && free.every(({ employee }) => chosen.has(employee.id));

  // The month the group runs next may be one nobody can be moved in yet (a run of their group covers it): the first that works is proposed instead.
  const firstFree = asked === undefined && state.status === 'ready' && !list.searched && free.length === 0 ? found.flatMap(({ movable_from: from }) => from ?? []).sort()[0] : undefined;
  useEffect(() => {
    if (firstFree) setAsked(firstFree);
  }, [firstFree]);

  /** Why he cannot be moved in the month of the list; null = he can. */
  function reasonOf(person: GroupPerson): string | null {
    if (person.movable_from === list.month) return null;
    return person.movable_from ? t('paySettings.people.freeFrom', { month: monthLabel(person.movable_from) }) : (whyNotOf(person, group.id) ?? t('paySettings.people.fixed'));
  }

  function choose(people: readonly GroupPerson[], on: boolean) {
    setErrors((before) => ({ ...before, people: undefined }));
    setChosen((before) => {
      const next = new Map(before);
      for (const person of people) {
        if (on) next.set(person.employee.id, { person, listed: list.month! });
        else next.delete(person.employee.id);
      }
      return next;
    });
  }

  function close() {
    if (saving) return;
    const done = placing.summary();
    if (done) onPlaced([done.message, moves.leftOut].filter(Boolean).join('\n'), done.complete && !moves.leftOut, done.moved);
    else onClose();
  }

  async function submit() {
    if (saving) return;
    const next: typeof errors = {};
    if (chosen.size === 0) next.people = 'paySettings.people.noneChosen';
    if (!isMonth(month)) next.month = 'groups.place.err.monthRequired';
    setErrors(next);
    if (next.people || next.month) return;
    // Not known yet who has a saved move: the question stands above the button.
    if (!moves.ready) return;
    if (moves.people.length === 0) {
      setErrors({ people: 'paySettings.people.saved.nobodyLeft' });
      return;
    }
    const { leftOut } = moves;
    const { rest, summary } = await placing.place(moves.people, month);
    if (rest.length === 0 && summary) {
      onPlaced([summary.message, leftOut].filter(Boolean).join('\n'), summary.complete && !leftOut, summary.moved);
      return;
    }
    const stay = new Set([...rest.map(({ id }) => id), ...(leftOut ? moves.held.map(({ id }) => id) : [])]);
    setChosen(new Map([...chosen].filter(([id]) => stay.has(id)).map(([id, { person }]) => [id, { person, listed: '' }])));
    setRound((before) => before + 1);
    // Who was moved is no longer one of the others, and somebody may have moved meanwhile.
    list.reload();
    // What happened stands at the top of the panel.
    requestAnimationFrame(() => topRef.current?.focus());
  }

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : close())}>
      <DrawerContent
        closeLabel={t('common.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const taken = document.activeElement !== null && document.activeElement !== document.body;
          if (!taken && opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <div className="flex min-h-0 grow flex-col gap-3.5 overflow-y-auto px-5.5 py-4.5 *:shrink-0">
          <div>
            <DialogTitle className="text-xl">{t('paySettings.people.pickTitle')}</DialogTitle>
            <DialogDescription className="mt-2">{t('paySettings.people.pickAbout', { group: groupName(group), entity })}</DialogDescription>
          </div>
          <div ref={topRef} tabIndex={-1} className="flex flex-col gap-3 outline-none empty:hidden">
            {placing.failure ? <SaveFailureMessage failure={placing.failure} /> : null}
            <PlacingResults results={placing.results} groupOff={placing.groupOff} />
          </div>
          <div className="flex gap-2.5 rounded-input border border-s-4 border-border border-s-foreground px-4 py-3 text-sm">
            <InfoIcon className="mt-0.5 size-4.5 shrink-0" aria-hidden="true" />
            <div>
              <p className="font-semibold">{t('paySettings.people.cannotTitle')}</p>
              <ul className="mt-1 list-disc ps-4 text-control text-muted-foreground">
                {(['run', 'already', 'entity'] as const).map((rule) => (
                  <li key={rule}>{t(`paySettings.people.cannot.${rule}`)}</li>
                ))}
              </ul>
            </div>
          </div>
          <Field label={t('groups.place.month')} required hint={t('paySettings.people.monthHint')} error={errors.month ? t(errors.month) : undefined}>
            {(control) => (
              <Input
                {...control}
                type="month"
                className="max-w-60"
                value={month}
                onChange={(event) => {
                  setTypedMonth(event.target.value);
                  if (isMonth(event.target.value)) setAsked(event.target.value);
                  setErrors({});
                }}
              />
            )}
          </Field>
          <div className="flex flex-wrap items-center gap-2.5">
            <PeopleSearch value={list.typed} onChange={list.setTyped} />
            <PeopleFilter legalEntityId={group.legal_entity_id} filters={list.filters} onFilters={list.setFilters} />
          </div>
          {errors.people ? (
            <InlineMessage tone="danger" role="alert">
              {t(errors.people)}
            </InlineMessage>
          ) : null}
          {state.status === 'loading' ? (
            <LoadingState lines={5} />
          ) : state.status === 'failed' ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t(state.failure.kind === 'denied' ? 'groups.place.peopleDenied' : 'paySettings.people.failed')}</p>
              {state.failure.kind === 'denied' ? null : (
                <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={list.reload}>
                  {t('landing.retry')}
                </Button>
              )}
            </InlineMessage>
          ) : found.length === 0 ? (
            <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t(list.filtered ? 'paySettings.people.noMatchFilter' : list.searched ? 'groups.place.none' : 'paySettings.people.nobodyElse')}</p>
          ) : (
            <>
              <PeopleShown list={list} />
              <TableRegion label={t('paySettings.people.listLabel')}>
                <table className="w-full text-sm">
                  <caption className="sr-only">{t('paySettings.people.listLabel')}</caption>
                  <thead className="bg-table-head">
                    <tr>
                      <th scope="col" className="w-12 px-3.5 text-start">
                        <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={allChosen} disabled={saving || free.length === 0} onChange={(event) => choose(free, event.target.checked)} />
                      </th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.groupNow')}</th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.unit')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {found.map((person) => {
                      const { id, employee_code: code } = person.employee;
                      const reason = reasonOf(person);
                      const note = reason ?? nextMoveOf(person);
                      return (
                        <tr key={id} className="border-t border-border">
                          <td className={cellClasses}>
                            <input
                              type="checkbox"
                              className="block size-4 accent-primary disabled:opacity-50"
                              aria-label={labelOf(person)}
                              aria-describedby={note ? `why-${id}` : undefined}
                              checked={chosen.has(id)}
                              // Who was chosen for another month can still be taken out.
                              disabled={saving || (reason !== null && !chosen.has(id))}
                              onChange={(event) => choose([person], event.target.checked)}
                            />
                          </td>
                          <PersonCell name={nameOf(person)} code={code} note={note} noteId={`why-${id}`} />
                          <td className={cn(cellClasses, 'text-muted-foreground')}>{groupOf(person.pay_group_id)}</td>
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
        </div>
        <div className="flex max-h-1/2 shrink-0 flex-col gap-2.5 overflow-y-auto border-t border-border px-5.5 py-3 empty:hidden *:shrink-0">
          {chosen.size > 0 ? (
            <>
              <ul aria-label={t('paySettings.people.moveList')} className="max-h-32 list-disc overflow-y-auto rounded-input bg-muted py-2 ps-8 pe-3 text-sm empty:hidden">
                {going.map(({ person }) => {
                  const note = moves.notes.get(person.employee.id);
                  return (
                    <li key={person.employee.id}>
                      <bdi>{labelOf(person)}</bdi>
                      {isAway.has(person.employee.id) ? <span className="text-xs text-muted-foreground"> ({t('paySettings.people.notHere')})</span> : null}
                      {note ? <span className="block text-xs text-warning-fg">{note}</span> : null}
                    </li>
                  );
                })}
              </ul>
              <ChosenAway away={away} disabled={saving} onClear={(people) => choose(people, false)} />
              <MoveCutoffs groups={groups.filter(({ id }) => id === group.id || going.some(({ person }) => person.pay_group_id === id))} />
              <SavedMovesQuestion moves={moves} month={month} disabled={saving} denied={t('groups.place.peopleDenied')} />
            </>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
          <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={close}>
            {t(placing.results.length > 0 ? 'common.close' : 'paySettings.cancel')}
          </Button>
          <Button type="button" className="max-md:h-11" aria-disabled={saving || undefined} aria-busy={saving || undefined} onClick={() => void submit()}>
            {placing.progress ? t('paySettings.people.placing', { at: placing.progress.at, of: placing.progress.of }) : t('paySettings.people.choose')}
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {chosen.size > 0 && !saving ? t('paySettings.people.chosen', { n: chosen.size }) : null}
          </p>
        </div>
      </DrawerContent>
    </Dialog>
  );
}
