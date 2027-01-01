import { ListFilterIcon } from 'lucide-react';
import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { PeopleSearch, PersonCell, cellClasses, headClasses } from '../../payGroups/peopleUi';
import type { TripCandidate } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { TripPerson } from './tripPolicy';
import { FILTERS, useTripCandidates } from './useTripCandidates';

const personOf = ({ employee, active }: TripCandidate): TripPerson => ({ id: employee.id, code: employee.employee_code, name_ar: employee.full_name_ar, name_en: employee.full_name_en, active });

/** Chooses the employees of a trip policy, in a drawer over its form. The server says who can be chosen and who has another policy. */
export function TripEmployees({ policyId, chosen: before, onClose, onChosen }: { policyId: string | null; chosen: readonly TripPerson[]; onClose: () => void; onChosen: (people: readonly TripPerson[]) => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const list = useTripCandidates(policyId);
  const [chosen, setChosen] = useState<ReadonlyMap<string, TripPerson>>(() => new Map(before.map((person) => [person.id, person])));
  const [filtering, setFiltering] = useState(false);
  const { state, people, options, more, filters } = list;
  const free = people.filter((person) => person.other_policy === null);
  const allChosen = free.length > 0 && free.every(({ employee }) => chosen.has(employee.id));
  const active = Object.keys(filters).length;

  function choose(some: readonly TripCandidate[], on: boolean) {
    setChosen((now) => {
      const next = new Map(now);
      for (const person of some) {
        if (on) next.set(person.employee.id, personOf(person));
        else next.delete(person.employee.id);
      }
      return next;
    });
  }

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('common.close')}>
        <div className="flex min-h-0 grow flex-col gap-3.5 overflow-y-auto px-5.5 py-4.5 *:shrink-0">
          <div>
            <DialogTitle className="text-xl">{t('paySettings.expenses.trip.choosePeople')}</DialogTitle>
            <DialogDescription className="mt-2">{t('paySettings.expenses.trip.pick.about')}</DialogDescription>
          </div>
          <div className="flex flex-wrap items-center gap-2.5">
            <PeopleSearch value={list.typed} onChange={list.setTyped} />
            <Button type="button" variant="outline" className="max-md:h-11" aria-expanded={filtering} aria-controls="trip-filters" onClick={() => setFiltering(!filtering)}>
              <ListFilterIcon aria-hidden="true" />
              {active > 0 ? t('paySettings.expenses.trip.pick.filterOn', { n: active }) : t('paySettings.expenses.trip.pick.filter')}
            </Button>
          </div>
          <div id="trip-filters" hidden={!filtering} className="rounded-card border border-border p-3.5">
            <div className="grid gap-3.5 sm:grid-cols-2">
              {FILTERS.filter(({ options: key }) => options?.[key] !== null).map(({ options: key, filter }) => (
                <Field key={filter} label={t(`paySettings.expenses.trip.pick.${key}`)}>
                  {(control) => (
                    <Select
                      {...control}
                      value={filters[filter] ?? ''}
                      disabled={!options?.[key]?.length}
                      onChange={({ target }) => {
                        const others = Object.entries(filters).filter(([name]) => name !== filter);
                        list.setFilters(Object.fromEntries(target.value ? [...others, [filter, target.value]] : others));
                      }}
                    >
                      <option value="">{t('paySettings.expenses.trip.pick.all')}</option>
                      {options?.[key]?.map((one) => (
                        <option key={one.id} value={one.id}>
                          {pick(one.name_ar, one.name_en)}
                        </option>
                      ))}
                    </Select>
                  )}
                </Field>
              ))}
            </div>
            <Button type="button" variant="ghost" size="sm" className="mt-3 max-md:h-11" disabled={active === 0} onClick={() => list.setFilters({})}>
              {t('paySettings.expenses.trip.pick.clear')}
            </Button>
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
              {t(list.narrowed ? 'paySettings.people.noMatch' : 'paySettings.expenses.trip.pick.nobody')}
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
                        <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={allChosen} disabled={free.length === 0} onChange={({ target }) => choose(free, target.checked)} />
                      </th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                      <th scope="col" className={headClasses}>{t('paySettings.expenses.trip.pick.job')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {people.map((person) => {
                      const { id, employee_code: code, full_name_ar: ar, full_name_en: en } = person.employee;
                      const name = pick(ar, en);
                      const note = person.other_policy
                        ? t('paySettings.expenses.trip.pick.other', { policy: person.other_policy.name })
                        : person.active
                          ? null
                          : t('paySettings.expenses.trip.pick.left');
                      return (
                        <tr key={id} className="border-t border-border">
                          <td className={cellClasses}>
                            <input
                              type="checkbox"
                              className="block size-4 accent-primary disabled:opacity-50"
                              aria-label={`${name} · ${code}`}
                              aria-describedby={note ? `trip-why-${id}` : undefined}
                              checked={chosen.has(id)}
                              // Whoever got another policy since he was chosen can still be taken out.
                              disabled={person.other_policy !== null && !chosen.has(id)}
                              onChange={({ target }) => choose([person], target.checked)}
                            />
                          </td>
                          <PersonCell name={name} code={code} note={note} noteId={`trip-why-${id}`} />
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
          <Button type="button" className="max-md:h-11" onClick={() => onChosen([...chosen.values()])}>
            {t('paySettings.expenses.trip.pick.use')}
          </Button>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={onClose}>
            {t('paySettings.cancel')}
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {t('paySettings.people.chosen', { n: chosen.size })}
          </p>
        </div>
      </DrawerContent>
    </Dialog>
  );
}
