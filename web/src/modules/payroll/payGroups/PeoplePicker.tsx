import type { Schemas } from '@datropix/api-client';
import { InfoIcon, SearchIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { monthOf } from '@/modules/leave/leaveModel';
import { peopleApi } from '@/modules/people/peopleApi';
import { isMonth } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
import { type Person, PlacingResults, usePlacing } from './placing';
import { PersonCell, headClasses, cellClasses } from './peopleUi';

/** How many employees the list reads at a time; more on demand. */
export const PLACE_LIST_SIZE = 50;
const SEARCH_DELAY_MS = 300;
type EmployeeRow = Schemas['EmployeePage']['items'][number];

/**
 * Employees are paid by this group from a month on (T-0250 S1, `placePayGroupMember`): one or several, chosen in a panel.
 * The server does not say beforehand who can be placed, so the panel names its rules, and each refusal comes with its
 * reason. Who was not placed stays chosen.
 */
export function PeoplePicker({
  group,
  entity,
  month: firstMonth,
  onClose,
  onPlaced,
}: {
  group: PayGroup;
  /** The name of the group's legal entity: only its employees are offered. */
  entity: string;
  /** The month to start with; this month when nothing better is known. */
  month?: string;
  onClose: () => void;
  /** Somebody was placed, or it is not known; with what to say, and whether everybody was. */
  onPlaced: (message: string, complete: boolean) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const groupName = useGroupName();
  const today = useTodayCivilDate();
  const [opener] = useState(() => document.activeElement);
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  const [unit, setUnit] = useState('');
  const [month, setMonth] = useState(() => firstMonth ?? monthOf(today));
  const [chosen, setChosen] = useState<ReadonlyMap<string, Person>>(new Map());
  const [errors, setErrors] = useState<{ people?: string; month?: string }>({});
  const placing = usePlacing(group);
  const saving = placing.progress !== null;
  const topRef = useRef<HTMLDivElement>(null);

  // The list is asked for when the typing pauses, not at every letter.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  const query = { legal_entity_id: group.legal_entity_id, q: search || undefined, org_unit_id: unit || undefined, limit: PLACE_LIST_SIZE };
  const asked = JSON.stringify(query);
  const people = useApiLoad(() => peopleApi.listEmployees(client, query), [client, asked]);
  // The pages after the first one, as long as the same is asked for (q976-7).
  const [added, setAdded] = useState<{ asked: string; items: EmployeeRow[]; next: string | null; state: 'idle' | 'loading' | 'failed' } | null>(null);
  const further = added?.asked === asked ? added : null;
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const first = people.state.status === 'ready' ? people.state.data : null;
  const found = first ? [...first.items, ...(further?.items ?? [])] : [];
  const next = further ? further.next : first?.page.has_more ? (first.page.next_cursor ?? null) : null;
  const personOf = (employee: EmployeeRow): Person => ({ id: employee.id, label: `${pick(employee.full_name_ar, employee.full_name_en)} · ${employee.employee_code}` });
  const allChosen = found.length > 0 && found.every(({ id }) => chosen.has(id));

  function choose(list: readonly Person[], on: boolean) {
    setErrors((before) => ({ ...before, people: undefined }));
    setChosen((before) => {
      const next = new Map(before);
      for (const person of list) {
        if (on) next.set(person.id, person);
        else next.delete(person.id);
      }
      return next;
    });
  }

  async function showMore() {
    if (!next || further?.state === 'loading') return;
    const before = { asked, items: further?.items ?? [], next };
    setAdded({ ...before, state: 'loading' });
    const outcome = await callApi(() => peopleApi.listEmployees(client, { ...query, cursor: next }));
    // Another search meanwhile: this page belongs to the old one.
    setAdded((now) => {
      if (now?.asked !== asked) return now;
      if (!outcome.ok) return { ...before, state: 'failed' };
      const known = new Set(found.map(({ id }) => id));
      const { items, page } = outcome.data;
      return { asked, items: [...before.items, ...items.filter(({ id }) => !known.has(id))], next: page.has_more ? (page.next_cursor ?? null) : null, state: 'idle' };
    });
  }

  function close() {
    if (saving) return;
    const done = placing.summary();
    if (done) onPlaced(done.message, done.complete);
    else onClose();
  }

  async function submit() {
    if (saving) return;
    const next: typeof errors = {};
    if (chosen.size === 0) next.people = 'paySettings.people.noneChosen';
    if (!isMonth(month)) next.month = 'groups.place.err.monthRequired';
    setErrors(next);
    if (next.people || next.month) return;
    const { rest, summary } = await placing.place([...chosen.values()], month);
    if (rest.length === 0 && summary) {
      onPlaced(summary.message, summary.complete);
      return;
    }
    setChosen(new Map(rest.map((person) => [person.id, person])));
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
                  setMonth(event.target.value);
                  setErrors((before) => ({ ...before, month: undefined }));
                }}
              />
            )}
          </Field>
          <div className="flex flex-wrap gap-2.5">
            <div className="relative min-w-0 grow basis-52">
              <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
              <Input type="search" className="ps-10" aria-label={t('groups.place.search')} placeholder={t('paySettings.people.search')} value={typed} onChange={(event) => setTyped(event.target.value)} />
            </div>
            {units.state.status === 'ready' && units.state.data.items.length > 0 ? (
              <Select className="grow basis-40 sm:max-w-52" aria-label={t('paySettings.people.unit')} value={unit} onChange={(event) => setUnit(event.target.value)}>
                <option value="">{t('paySettings.people.allUnits')}</option>
                {units.state.data.items.map((item) => (
                  <option key={item.id} value={item.id}>
                    {pick(item.name_ar, item.name_en)}
                  </option>
                ))}
              </Select>
            ) : null}
          </div>
          {errors.people ? (
            <InlineMessage tone="danger" role="alert">
              {t(errors.people)}
            </InlineMessage>
          ) : null}
          {people.state.status === 'loading' ? (
            <LoadingState lines={5} />
          ) : people.state.status === 'failed' ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t(people.state.failure.kind === 'denied' ? 'groups.place.peopleDenied' : 'paySettings.people.failed')}</p>
              {people.state.failure.kind === 'denied' ? null : (
                <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={people.reload}>
                  {t('landing.retry')}
                </Button>
              )}
            </InlineMessage>
          ) : found.length === 0 ? (
            <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('groups.place.none')}</p>
          ) : (
            <>
              <TableRegion label={t('paySettings.people.listLabel')}>
                <table className="w-full text-sm">
                  <caption className="sr-only">{t('paySettings.people.listLabel')}</caption>
                  <thead className="bg-table-head">
                    <tr>
                      <th scope="col" className="w-12 px-3.5 text-start">
                        <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={allChosen} disabled={saving} onChange={(event) => choose(found.map(personOf), event.target.checked)} />
                      </th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                      <th scope="col" className={headClasses}>{t('paySettings.people.unit')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {found.map((employee) => (
                      <tr key={employee.id} className="border-t border-border">
                        <td className={cellClasses}>
                          <input
                            type="checkbox"
                            className="block size-4 accent-primary"
                            aria-label={personOf(employee).label}
                            checked={chosen.has(employee.id)}
                            disabled={saving}
                            onChange={(event) => choose([personOf(employee)], event.target.checked)}
                          />
                        </td>
                        <PersonCell name={pick(employee.full_name_ar, employee.full_name_en)} code={employee.employee_code} />
                        <td className={cellClasses}>{pick(employee.org_unit_name_ar ?? '', employee.org_unit_name_en ?? '') || '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </TableRegion>
              <div className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
                <p role="status">{further?.state === 'failed' ? t('paySettings.people.moreFailed') : t('paySettings.people.shown', { n: found.length })}</p>
                {next ? (
                  <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={further?.state === 'loading' || undefined} onClick={() => void showMore()}>
                    {t(further?.state === 'loading' ? 'paySettings.people.loadingMore' : 'paySettings.people.showMore')}
                  </Button>
                ) : null}
              </div>
            </>
          )}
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
