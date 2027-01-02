import { DeleteIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { mayListRoute } from '@/app/routePermissions';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { TIME_PATHS } from '@/modules/time/paths';
import type { EmployeeRule } from '@/modules/time/scheduleTypes';
import { useScheduleTranslation } from '@/modules/time/useScheduleTranslation';
import { PersonCell, cellClasses, headClasses } from '../../payGroups/peopleUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { AddExemptions } from './AddExemptions';
import { EXEMPTION_KINDS, type Exemption, type ExemptionKind, type Outcome, endAll, loadExemptions } from './exemptModel';
import { KIND_NAME } from './kindName';
import { Outcomes } from './Outcomes';

interface Leaving {
  /** The employee. */
  id: string;
  label: string;
  rules: readonly EmployeeRule[];
  /** All of them end, also one of the other kind. */
  kinds: readonly ExemptionKind[];
}

const NOBODY: readonly Exemption[] = [];
/** How many people: one can have two exemptions. */
const peopleIn = (some: readonly Exemption[]) => new Set(some.map(({ rule }) => rule.employee_id)).size;

/**
 * Who is exempt, now or from a later day: from attendance deductions alone (T-0284), or from punching, with no judged days
 * at all (T-0144). Several are added at once and taken out from today on. Periods, reasons and the other special cases are
 * changed on their own page.
 */
export function ExemptTab({ head }: { head: ReactNode }) {
  const { t } = usePayrollTranslation();
  const schedule = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { can } = usePermissions();
  const mayManage = can(PERMISSION.timeExemptionManage);
  const mayReadCompany = can(PERMISSION.employeeRead);
  const { state, reload } = useApiLoad(() => loadExemptions(client, today, mayReadCompany), [client, today, mayReadCompany]);
  const all = state.status === 'ready' ? state.data : NOBODY;
  const [typed, setTyped] = useState('');
  const [kind, setKind] = useState<ExemptionKind | ''>('');
  const [unit, setUnit] = useState('');
  const [area, setArea] = useState('');
  const [place, setPlace] = useState('');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [none, setNone] = useState(false);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<readonly string[] | null>(null);
  const [said, setSaid] = useState<{ text: string; complete: boolean } | null>(null);
  const saidRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (said) saidRef.current?.focus();
  }, [said]);

  const nameOf = ({ person }: Exemption) => (person ? pick(person.full_name_ar, person.full_name_en) : t('paySettings.exempt.unknown'));
  const labelOf = (one: Exemption) => (one.person ? `${nameOf(one)} · ${one.person.employee_code}` : nameOf(one));
  const kindOf = (one: ExemptionKind) => schedule.t(KIND_NAME[one]);
  // The list says where each works, also of somebody whose record the reader may not open.
  const inWords = (name: { name_ar: string; name_en: string } | null | undefined) => (name ? pick(name.name_ar, name.name_en) : '');
  const jobOf = ({ rule }: Exemption) => inWords(rule.job_title);
  const unitOf = ({ rule }: Exemption) => inWords(rule.org_unit);
  const areaOf = ({ person }: Exemption) => pick(person?.area_name_ar ?? '', person?.area_name_en ?? '');
  const placeOf = ({ rule }: Exemption) => inWords(rule.work_location);
  const choicesOf = (read: (one: Exemption) => string) => [...new Set(all.map(read).filter(Boolean))].sort((a, b) => a.localeCompare(b));
  const wanted = typed.trim().toLowerCase();
  const shown = all.filter(
    (one) => (!kind || one.kind === kind) && (!unit || unitOf(one) === unit) && (!area || areaOf(one) === area) && (!place || placeOf(one) === place) && [one.person?.full_name_ar, one.person?.full_name_en, one.person?.employee_code].some((word) => (word ?? '').toLowerCase().includes(wanted)),
  );
  // A case that also holds reduced Ramadan hours is not ended here, and with it he would stay exempt whatever else ends.
  const held = new Set(all.filter(({ rule }) => rule.ramadan_reduced).map(({ rule }) => rule.employee_id));
  const free = shown.filter(({ rule }) => !held.has(rule.employee_id));
  // People are chosen, not exemptions: two over the same days go together.
  const everybody = peopleIn(all);
  // The list also has those who are not exempt yet: the title counts those of today.
  const exemptNow = peopleIn(all.filter(({ rule }) => rule.effective_from <= today));
  const later = everybody - exemptNow;
  const picked = [...chosen].filter((id) => all.some(({ rule }) => rule.employee_id === id));

  function leavingOf(id: string): Leaving {
    const his = all.filter(({ rule }) => rule.employee_id === id);
    return { id, label: his[0] ? labelOf(his[0]) : t('paySettings.exempt.unknown'), rules: his.map(({ rule }) => rule), kinds: EXEMPTION_KINDS.filter((each) => his.some((one) => one.kind === each)) };
  }
  function noteOf({ rule }: Exemption): string {
    const period = rule.effective_from > today ? t('paySettings.exempt.starts', { from: dates.civil(rule.effective_from) }) : t('paySettings.exempt.since', { from: dates.civil(rule.effective_from) });
    return [period, rule.effective_to ? t('paySettings.exempt.until', { to: dates.civil(rule.effective_to) }) : ''].filter(Boolean).join(' · ');
  }
  function choose(some: readonly Exemption[], on: boolean) {
    setNone(false);
    setChosen((before) => {
      const next = new Set(before);
      for (const { rule } of some) {
        if (on) next.add(rule.employee_id);
        else next.delete(rule.employee_id);
      }
      return next;
    });
  }
  function done(text: string, complete: boolean) {
    setAdding(false);
    setRemoving(null);
    setChosen(new Set());
    setSaid({ text, complete });
    reload();
  }
  const open = (what: () => void) => {
    setSaid(null);
    what();
  };

  return (
    <>
      {head}
      <div className="mx-auto max-w-248">
        <div ref={saidRef} role="status" tabIndex={-1} className="outline-none">
          {said ? (
            <InlineMessage tone={said.complete ? 'success' : 'warning'} className="mb-5">
              {said.text}
            </InlineMessage>
          ) : null}
        </div>
        <SettingsCard
          id="exempt-people"
          title={state.status === 'ready' ? t('paySettings.exempt.titleOf', { n: exemptNow }) : t('paySettings.exempt.title')}
          about={t('paySettings.exempt.about')}
          action={
            mayManage && state.status === 'ready' ? (
              <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => open(() => setAdding(true))}>
                <PlusIcon aria-hidden="true" />
                {t('paySettings.exempt.add')}
              </Button>
            ) : null
          }
        >
          {later > 0 ? <p className="text-sm text-muted-foreground">{t('paySettings.exempt.later', { n: later })}</p> : null}
          <dl className="grid gap-3 text-sm md:grid-cols-2">
            {EXEMPTION_KINDS.map((one) => (
              <div key={one} className="rounded-input bg-muted px-3.5 py-3">
                <dt className="font-semibold">{kindOf(one)}</dt>
                <dd className="mt-1 text-muted-foreground">{t(`paySettings.exempt.kindAbout.${one}`)}</dd>
              </div>
            ))}
          </dl>
          {mayListRoute(TIME_PATHS.specialCases, can) ? (
            <p className="text-sm text-muted-foreground">
              {t('paySettings.exempt.more')}{' '}
              <Link href={TIME_PATHS.specialCases} className={cn('rounded-input text-foreground underline underline-offset-4 hover:no-underline', focusRingClasses)}>
                {t('paySettings.exempt.moreLink')}
              </Link>
              .
            </p>
          ) : null}
          {state.status === 'loading' ? (
            <LoadingState lines={6} />
          ) : state.status === 'failed' ? (
            <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
          ) : all.length === 0 ? (
            <p role="status" className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">
              {t('paySettings.exempt.empty')}
            </p>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-2.5">
                <Input type="search" className="w-auto min-w-0 grow basis-52 sm:max-w-67" aria-label={t('paySettings.exempt.search')} placeholder={t('paySettings.exempt.search')} value={typed} onChange={(event) => setTyped(event.target.value)} />
                <Filter label={t('paySettings.exempt.kind')} every={t('paySettings.exempt.allKinds')} choices={EXEMPTION_KINDS} nameOf={kindOf} value={kind} onChange={setKind} />
                <Filter label={t('paySettings.exempt.unit')} every={t('paySettings.exempt.allUnits')} choices={choicesOf(unitOf)} value={unit} onChange={setUnit} />
                <Filter label={t('paySettings.exempt.area')} every={t('paySettings.exempt.allAreas')} choices={choicesOf(areaOf)} value={area} onChange={setArea} />
                <Filter label={t('paySettings.exempt.location')} every={t('paySettings.exempt.allLocations')} choices={choicesOf(placeOf)} value={place} onChange={setPlace} />
                {mayManage ? (
                  <Button type="button" variant="ghost" className="ms-auto max-md:h-11" aria-haspopup="dialog" onClick={() => (picked.length === 0 ? setNone(true) : open(() => setRemoving(picked)))}>
                    <DeleteIcon className="ltr:-scale-x-100" aria-hidden="true" />
                    {t('paySettings.exempt.remove')}
                    {picked.length > 0 ? <bdi className="tabular-nums">({picked.length})</bdi> : null}
                  </Button>
                ) : null}
              </div>
              {none ? (
                <InlineMessage tone="danger" role="alert">
                  {t('paySettings.exempt.noneChosen')}
                </InlineMessage>
              ) : null}
              <div className="flex flex-wrap gap-x-6 gap-y-1 text-sm text-muted-foreground">
                {mayManage ? <p role="status">{t('paySettings.people.chosenOf', { n: picked.length, total: everybody })}</p> : null}
                <p role="status" className="empty:hidden">
                  {shown.length === 0 ? t('paySettings.exempt.noMatch') : shown.length < all.length ? t('paySettings.people.shownOf', { n: peopleIn(shown), total: everybody }) : null}
                </p>
              </div>
              {shown.length > 0 ? (
                <TableRegion label={t('paySettings.exempt.title')}>
                  <table className="w-full text-sm">
                    <caption className="sr-only">{t('paySettings.exempt.title')}</caption>
                    <thead className="bg-table-head">
                      <tr>
                        {mayManage ? (
                          <th scope="col" className="w-12 px-3.5 text-start">
                            <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} disabled={free.length === 0} checked={free.length > 0 && free.every(({ rule }) => chosen.has(rule.employee_id))} onChange={(event) => choose(free, event.target.checked)} />
                          </th>
                        ) : null}
                        {(['people.name', 'exempt.unit', 'exempt.area', 'exempt.location', 'exempt.kind', 'exempt.job'] as const).map((key) => (
                          <th key={key} scope="col" className={headClasses}>{t(`paySettings.${key}`)}</th>
                        ))}
                        {mayManage ? (
                          <th scope="col" className="w-12">
                            <span className="sr-only">{t('paySettings.exempt.remove')}</span>
                          </th>
                        ) : null}
                      </tr>
                    </thead>
                    <tbody>
                      {shown.map((one) => {
                        const { rule, person } = one;
                        const isHeld = held.has(rule.employee_id);
                        return (
                          <tr key={rule.id} className="border-t border-border">
                            {mayManage ? (
                              <td className={cellClasses}>
                                <input type="checkbox" className="block size-4 accent-primary disabled:opacity-50" aria-label={labelOf(one)} aria-describedby={isHeld ? `exempt-${rule.id}` : undefined} disabled={isHeld} checked={chosen.has(rule.employee_id)} onChange={(event) => choose([one], event.target.checked)} />
                              </td>
                            ) : null}
                            <PersonCell name={nameOf(one)} code={person?.employee_code ?? '—'} about={noteOf(one)} note={isHeld && mayManage ? t('paySettings.exempt.both') : null} noteId={`exempt-${rule.id}`} />
                            <td className={cellClasses}>{unitOf(one) || '—'}</td>
                            <td className={cellClasses}>{areaOf(one) || '—'}</td>
                            <td className={cellClasses}>{placeOf(one) || '—'}</td>
                            <td className={cn(cellClasses, 'min-w-36')}>{kindOf(one.kind)}</td>
                            <td className={cellClasses}>{jobOf(one) || '—'}</td>
                            {mayManage ? (
                              <td className="pe-2 text-end">
                                {isHeld ? null : (
                                  <Button type="button" size="icon" variant="ghost" className="max-md:size-11" aria-haspopup="dialog" aria-label={t('paySettings.exempt.removeOne', { name: nameOf(one) })} onClick={() => open(() => setRemoving([rule.employee_id]))}>
                                    <Trash2Icon aria-hidden="true" />
                                  </Button>
                                )}
                              </td>
                            ) : null}
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </TableRegion>
              ) : null}
            </>
          )}
        </SettingsCard>
      </div>
      {adding ? (
        <AddExemptions exempted={new Set(all.map(({ rule }) => rule.employee_id))} onClose={() => setAdding(false)} onDone={(count, complete) => done(t('paySettings.exempt.added', { count }), complete)} />
      ) : null}
      {removing ? <RemoveDialog people={removing.map(leavingOf)} kindOf={kindOf} today={today} onClose={() => setRemoving(null)} onDone={(count, complete) => done(t('paySettings.exempt.removed', { count }), complete)} /> : null}
    </>
  );
}

function Filter<T extends string>({ label, every, choices, nameOf = (one) => one, value, onChange }: { label: string; every: string; choices: readonly T[]; nameOf?: (one: T) => string; value: T | ''; onChange: (value: T | '') => void }) {
  if (choices.length < 2 && !value) return null;
  return (
    <Select className="w-auto max-w-full min-w-40 max-md:h-11" aria-label={label} value={value} onChange={(event) => onChange(event.target.value as T | '')}>
      <option value="">{every}</option>
      {choices.map((one) => (
        <option key={one} value={one}>
          {nameOf(one)}
        </option>
      ))}
    </Select>
  );
}

/** The question before they are judged again, and what became of each when the server did not take them all. */
function RemoveDialog({ people, kindOf, today, onClose, onDone }: { people: readonly Leaving[]; kindOf: (kind: ExemptionKind) => string; today: string; onClose: () => void; onDone: (count: number, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [left, setLeft] = useState(people);
  const [at, setAt] = useState<number | null>(null);
  const [outcomes, setOutcomes] = useState<readonly Outcome[]>([]);
  const [gone, setGone] = useState(0);

  async function submit() {
    setAt(0);
    const after = await endAll(client, left, today, outcomes.length > 0, setAt);
    setAt(null);
    const now = gone + after.filter(({ result }) => result === 'done').length;
    if (after.every(({ result }) => result === 'done')) {
      onDone(now, true);
      return false;
    }
    setGone(now);
    setOutcomes(after);
    setLeft(left.filter(({ id }) => after.some((one) => one.id === id && one.result !== 'done')));
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.exempt.removeTitle')}
      description={t('paySettings.exempt.removeAbout')}
      saving={at !== null}
      savingLabel={at === null ? undefined : t('paySettings.exempt.saving', { at, of: left.reduce((sum, { rules }) => sum + rules.length, 0) })}
      failure={null}
      hasErrors={false}
      // Of somebody with two exemptions one may have ended: after a try the list is read again.
      onClose={() => (outcomes.length > 0 ? onDone(gone, false) : onClose())}
      onSubmit={submit}
      submitLabel={t('paySettings.exempt.remove')}
      submitVariant="destructive"
      dismissLabel={outcomes.length > 0 ? t('common.close') : undefined}
    >
      <Outcomes of={outcomes} />
      {outcomes.length === 0 ? (
        <ul aria-label={t('paySettings.exempt.removeList')} className="max-h-48 list-disc overflow-y-auto rounded-input bg-muted py-3 ps-8 pe-3 text-sm">
          {left.map(({ id, label, kinds }) => (
            <li key={id}>
              <bdi>{label}</bdi>
              <span className="block text-xs text-muted-foreground">{kinds.map(kindOf).join(' · ')}</span>
            </li>
          ))}
        </ul>
      ) : null}
    </FormDialog>
  );
}
