import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { InlineMessage, Select } from '@/components/ui/field';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { PeopleSearch, PersonCell, cellClasses, headClasses } from '../../payGroups/peopleUi';
import type { HourPolicyEmployee } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type HourDraft, type HourPerson, personOf } from './hourPolicy';
import { useHourEmployees } from './useHourEmployees';

type Chosen = Pick<HourDraft, 'added' | 'removed'>;
interface Props extends Chosen {
  /** null = a new policy. */
  policyId: string | null;
  /** How many are placed in it now. */
  count: number;
  onClose: () => void;
  onChosen: (people: Chosen) => void;
}

/** Chooses who is placed in an hour policy, in a drawer over its form. Whoever is in another policy can be chosen too: he leaves that one. */
export function HourEmployees({ policyId, count, added: addedBefore, removed: removedBefore, onClose, onChosen }: Props) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const [own, setOwn] = useState(false);
  const list = useHourEmployees(own ? policyId : null);
  const [{ added, removed }, setChosen] = useState<Chosen>({ added: addedBefore, removed: removedBefore });
  const { state, people, more } = list;
  const isIn = ({ policy }: HourPolicyEmployee) => policyId !== null && policy?.id === policyId;
  const isChosen = (person: HourPolicyEmployee) => (isIn(person) ? !removed.has(person.employee.id) : added.has(person.employee.id));

  function choose(some: readonly HourPolicyEmployee[], on: boolean) {
    setChosen((now) => {
      const added = new Map<string, HourPerson>(now.added);
      const removed = new Map<string, HourPerson>(now.removed);
      for (const person of some) {
        // Only what changes is kept: whoever is in it is taken out or not, and whoever is not is added or not.
        const changes = isIn(person) ? removed : added;
        if (isIn(person) === on) changes.delete(person.employee.id);
        else changes.set(person.employee.id, personOf(person));
      }
      return { added, removed };
    });
  }
  function noteOf({ active, policy }: HourPolicyEmployee): string | null {
    if (!active) return t('paySettings.expenses.trip.pick.left');
    return policy && policy.id !== policyId ? t('paySettings.hours.pick.other', { policy: pick(policy.name_ar, policy.name_en ?? '') || policy.name_ar, n: policy.hours }) : null;
  }

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('common.close')}>
        <div className="flex min-h-0 grow flex-col gap-3.5 overflow-y-auto px-5.5 py-4.5 *:shrink-0">
          <div>
            <DialogTitle className="text-xl">{t('paySettings.hours.choosePeople')}</DialogTitle>
            <DialogDescription className="mt-2">{t('paySettings.hours.pick.about')}</DialogDescription>
          </div>
          <div className="flex flex-wrap items-center gap-2.5">
            <PeopleSearch value={list.typed} onChange={list.setTyped} />
            {policyId ? (
              <Select className="w-auto max-w-full min-w-40 max-md:h-11" aria-label={t('paySettings.hours.pick.show')} value={own ? 'own' : 'all'} onChange={({ target }) => setOwn(target.value === 'own')}>
                <option value="all">{t('paySettings.hours.pick.all')}</option>
                <option value="own">{t('paySettings.hours.pick.own')}</option>
              </Select>
            ) : null}
          </div>
          {state.status === 'loading' ? (
            <LoadingState lines={5} />
          ) : state.status === 'failed' ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t('paySettings.people.failed')}</p>
              <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={list.reload}>
                {t('landing.retry')}
              </Button>
            </InlineMessage>
          ) : people.length === 0 ? (
            <p role="status" className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">
              {t(list.searched ? 'paySettings.people.noMatch' : own ? 'paySettings.hours.nobody' : 'paySettings.expenses.trip.pick.nobody')}
            </p>
          ) : (
            <>
              <p role="status" className="text-sm text-muted-foreground">
                {t('paySettings.people.shownOf', { n: people.length, total: list.total })}
              </p>
              <TableRegion label={t('paySettings.people.listLabel')}>
                <table className="w-full text-sm">
                  <caption className="sr-only">{t('paySettings.people.listLabel')}</caption>
                  <thead className="bg-table-head">
                    <tr>
                      <th scope="col" className="w-12 px-3.5 text-start">
                        <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={people.every(isChosen)} onChange={({ target }) => choose(people, target.checked)} />
                      </th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                      <th scope="col" className={headClasses}>{t('paySettings.expenses.trip.pick.job')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {people.map((person) => {
                      const { id, employee_code: code, full_name_ar: ar, full_name_en: en } = person.employee;
                      const name = pick(ar, en);
                      const note = noteOf(person);
                      return (
                        <tr key={id} className="border-t border-border">
                          <td className={cellClasses}>
                            <input type="checkbox" className="block size-4 accent-primary" aria-label={`${name} · ${code}`} aria-describedby={note ? `hours-note-${id}` : undefined} checked={isChosen(person)} onChange={({ target }) => choose([person], target.checked)} />
                          </td>
                          <PersonCell name={name} code={code} note={note} noteId={`hours-note-${id}`} />
                          <td className={cellClasses}>{pick(person.job_title_ar ?? '', person.job_title_en ?? '') || '—'}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </TableRegion>
              {more ? (
                <div className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
                  <p role="status" className="empty:hidden">
                    {more.state === 'failed' ? t('paySettings.people.moreFailed') : null}
                  </p>
                  <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={more.state === 'loading' || undefined} onClick={more.show}>
                    {t(more.state === 'loading' ? 'paySettings.people.loadingMore' : 'paySettings.people.showMore')}
                  </Button>
                </div>
              ) : null}
            </>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
          <Button type="button" className="max-md:h-11" onClick={() => onChosen({ added, removed })}>
            {t('paySettings.expenses.trip.pick.use')}
          </Button>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={onClose}>
            {t('paySettings.cancel')}
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {t('paySettings.people.chosen', { n: count + added.size - removed.size })}
          </p>
        </div>
      </DrawerContent>
    </Dialog>
  );
}
