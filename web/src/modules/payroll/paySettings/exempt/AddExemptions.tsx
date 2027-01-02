import { useEffect, useRef, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { peopleApi } from '@/modules/people/peopleApi';
import { Choice } from '@/modules/loans/ChangeFields';
import { EMPLOYEE_RULE_REASONS, type EmployeeRuleReason } from '@/modules/time/scheduleTypes';
import { useScheduleTranslation } from '@/modules/time/useScheduleTranslation';
import { PersonCell, cellClasses, headClasses } from '../../payGroups/peopleUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { EXEMPTION_KINDS, type ExemptionKind, type Outcome, exemptAll } from './exemptModel';
import { KIND_NAME } from './kindName';
import { Outcomes } from './Outcomes';

const PAGE = 50;
const SEARCH_DELAY_MS = 300;

/** Several employees at once into an exemption of one kind, with one period and one reason. Who is in it already is not offered. */
export function AddExemptions({ exempted, onClose, onDone }: { exempted: ReadonlySet<string>; onClose: () => void; /** Somebody was added: how many, and whether everybody was. */ onDone: (count: number, complete: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const schedule = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const [opener] = useState(() => document.activeElement);
  const list = useEmployeePages();
  const [chosen, setChosen] = useState<ReadonlyMap<string, string>>(new Map());
  const [kind, setKind] = useState<ExemptionKind>(EXEMPTION_KINDS[0]);
  const [from, setFrom] = useState(today);
  const [to, setTo] = useState('');
  const [reason, setReason] = useState<EmployeeRuleReason>('SENIOR');
  const [text, setText] = useState('');
  const [errors, setErrors] = useState<{ people?: string; from?: string; to?: string; text?: string }>({});
  const [at, setAt] = useState<number | null>(null);
  const [outcomes, setOutcomes] = useState<readonly Outcome[]>([]);
  const added = useRef(new Set<string>());
  const topRef = useRef<HTMLDivElement>(null);
  const saving = at !== null;
  const offered = list.people.filter(({ id }) => !exempted.has(id) && !added.current.has(id));
  const labelOf = (one: DirectoryEmployee) => `${pick(one.full_name_ar, one.full_name_en)} · ${one.employee_code}`;
  const error = (key: string | undefined) => (key ? t(`paySettings.exempt.${key}`) : undefined);

  function choose(people: readonly DirectoryEmployee[], on: boolean) {
    setErrors((before) => ({ ...before, people: undefined }));
    setChosen((before) => {
      const next = new Map(before);
      for (const one of people) {
        if (on) next.set(one.id, labelOf(one));
        else next.delete(one.id);
      }
      return next;
    });
  }

  function close() {
    if (saving) return;
    const unsure = outcomes.some(({ result }) => result === 'unknown');
    if (added.current.size > 0 || unsure) onDone(added.current.size, outcomes.every(({ result }) => result === 'done'));
    else onClose();
  }

  async function submit() {
    if (saving) return;
    const note = text.trim();
    const next: typeof errors = {};
    if (chosen.size === 0) next.people = 'noneChosen';
    if (!from) next.from = 'err.from';
    if (to && from && to < from) next.to = 'err.to';
    if ((reason === 'OTHER' && !note) || [...note].length > 200) next.text = 'err.reasonText';
    setErrors(next);
    if (Object.keys(next).length > 0) return;
    const rule = {
      punch_exempt: kind === 'PUNCH_EXEMPT',
      deduction_exempt: kind === 'DEDUCTION_EXEMPT',
      ramadan_reduced: false,
      effective_from: from,
      effective_to: to || null,
      reason_code: reason,
      reason_text: note || null,
    };
    setAt(0);
    const after = await exemptAll(client, kind, [...chosen].map(([id, label]) => ({ id, label })), rule, outcomes.length > 0, setAt);
    setAt(null);
    for (const { id, result } of after) if (result === 'done') added.current.add(id);
    if (after.every(({ result }) => result === 'done')) {
      onDone(added.current.size, true);
      return;
    }
    setOutcomes(after);
    setChosen(new Map(after.filter(({ result }) => result !== 'done').map(({ id, label }) => [id, label])));
    requestAnimationFrame(() => topRef.current?.focus());
  }

  const all = offered.length > 0 && offered.every(({ id }) => chosen.has(id));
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
            <DialogTitle className="text-xl">{t('paySettings.exempt.addTitle')}</DialogTitle>
            <DialogDescription className="mt-2">
              {t('paySettings.exempt.addAbout')}
            </DialogDescription>
          </div>
          <div ref={topRef} tabIndex={-1} className="flex flex-col gap-3 outline-none empty:hidden">
            <Outcomes of={outcomes} />
          </div>
          <fieldset disabled={saving} className="min-w-0">
            <Choice
              label={t('paySettings.exempt.kind')}
              name="exemption-kind"
              value={kind}
              onChange={setKind}
              options={EXEMPTION_KINDS.map((key) => ({ key, label: schedule.t(KIND_NAME[key]), about: t(`paySettings.exempt.kindAbout.${key}`) }))}
            />
          </fieldset>
          <div className="grid gap-3.5 sm:grid-cols-2">
            <Field label={t('paySettings.exempt.from')} required error={error(errors.from)}>
              {(control) => <Input {...control} type="date" value={from} disabled={saving} onChange={(event) => setFrom(event.target.value)} />}
            </Field>
            <Field label={t('paySettings.exempt.to')} hint={t('paySettings.exempt.toHint')} error={error(errors.to)}>
              {(control) => <Input {...control} type="date" min={from || undefined} value={to} disabled={saving} onChange={(event) => setTo(event.target.value)} />}
            </Field>
            <Field label={t('paySettings.exempt.reason')} required>
              {(control) => (
                <Select {...control} value={reason} disabled={saving} onChange={(event) => setReason(event.target.value as EmployeeRuleReason)}>
                  {EMPLOYEE_RULE_REASONS.map((code) => (
                    <option key={code} value={code}>
                      {schedule.t(`special.reason.${code.toLowerCase()}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            <Field label={t('paySettings.exempt.reasonText')} required={reason === 'OTHER'} hint={t('paySettings.exempt.reasonHint')} error={error(errors.text)}>
              {(control) => <Input {...control} value={text} disabled={saving} onChange={(event) => setText(event.target.value)} />}
            </Field>
          </div>
          <Input type="search" className="sm:max-w-67" aria-label={t('paySettings.exempt.search')} placeholder={t('paySettings.exempt.search')} value={list.typed} onChange={(event) => list.setTyped(event.target.value)} />
          {errors.people ? (
            <InlineMessage tone="danger" role="alert">
              {error(errors.people)}
            </InlineMessage>
          ) : null}
          {list.state === 'loading' ? (
            <LoadingState lines={5} />
          ) : list.state === 'failed' ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t('paySettings.people.failed')}</p>
              <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={list.reload}>
                {t('landing.retry')}
              </Button>
            </InlineMessage>
          ) : offered.length === 0 ? (
            <p role="status" className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">
              {t(list.typed.trim() ? 'paySettings.exempt.noMatch' : 'paySettings.exempt.nobody')}
            </p>
          ) : (
            <TableRegion label={t('paySettings.people.listLabel')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('paySettings.people.listLabel')}</caption>
                <thead className="bg-table-head">
                  <tr>
                    <th scope="col" className="w-12 px-3.5 text-start">
                      <input type="checkbox" className="block size-4 accent-primary" aria-label={t('paySettings.people.chooseAll')} checked={all} disabled={saving} onChange={(event) => choose(offered, event.target.checked)} />
                    </th>
                    <th scope="col" className={headClasses}>{t('paySettings.people.name')}</th>
                    <th scope="col" className={headClasses}>{t('paySettings.exempt.unit')}</th>
                  </tr>
                </thead>
                <tbody>
                  {offered.map((one) => (
                    <tr key={one.id} className="border-t border-border">
                      <td className={cellClasses}>
                        <input type="checkbox" className="block size-4 accent-primary" aria-label={labelOf(one)} checked={chosen.has(one.id)} disabled={saving} onChange={(event) => choose([one], event.target.checked)} />
                      </td>
                      <PersonCell name={pick(one.full_name_ar, one.full_name_en)} code={one.employee_code} />
                      <td className={cellClasses}>{pick(one.org_unit_name_ar ?? '', one.org_unit_name_en ?? '') || '—'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
          {list.more ? (
            <div className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
              {list.more === 'failed' ? <p role="status">{t('paySettings.people.moreFailed')}</p> : null}
              <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={list.more === 'loading' || undefined} onClick={() => void list.showMore()}>
                {t(list.more === 'loading' ? 'paySettings.people.loadingMore' : 'paySettings.people.showMore')}
              </Button>
            </div>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
          <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={close}>
            {t(outcomes.length > 0 ? 'common.close' : 'paySettings.cancel')}
          </Button>
          <Button type="button" className="max-md:h-11" aria-disabled={saving || undefined} aria-busy={saving || undefined} onClick={() => void submit()}>
            {saving ? t('paySettings.exempt.saving', { at, of: chosen.size }) : t('paySettings.exempt.submit')}
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {chosen.size > 0 && !saving ? t('paySettings.people.chosen', { n: chosen.size }) : null}
          </p>
        </div>
      </DrawerContent>
    </Dialog>
  );
}

/** The active employees the reader may see, a page at a time, with a search on the server; without the company's list his own team. */
function useEmployeePages() {
  const client = useApiClient();
  const mayReadCompany = usePermissions().can(PERMISSION.employeeRead);
  const [typed, setTyped] = useState('');
  const [q, setQ] = useState('');
  useEffect(() => {
    const timer = setTimeout(() => setQ(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);
  const read = async (cursor?: string): Promise<{ data?: { people: DirectoryEmployee[]; next: string | null }; error?: unknown; response: Response }> => {
    if (mayReadCompany) {
      const { data, error, response } = await peopleApi.listEmployees(client, { limit: PAGE, status: 'ACTIVE', q: q || undefined, cursor });
      return { data: data && { people: data.items, next: data.page.has_more ? (data.page.next_cursor ?? null) : null }, error, response };
    }
    const { data, error, response } = await peopleApi.listMyTeam(client);
    const wanted = q.toLowerCase();
    return { data: data && { people: data.items.filter((one) => [one.employee_code, one.full_name_ar, one.full_name_en].some((word) => word.toLowerCase().includes(wanted))), next: null }, error, response };
  };
  const { state, reload } = useApiLoad(() => read(), [client, mayReadCompany, q]);
  const first = state.status === 'ready' ? state.data : null;
  const [further, setFurther] = useState<{ after: typeof first; people: DirectoryEmployee[]; next: string | null; state: 'idle' | 'loading' | 'failed' } | null>(null);
  const added = first && further?.after === first ? further : null;
  const next = added ? added.next : (first?.next ?? null);

  async function showMore() {
    if (!first || !next || added?.state === 'loading') return;
    const before = { after: first, people: added?.people ?? [], next };
    setFurther({ ...before, state: 'loading' });
    const outcome = await callApi(() => read(next));
    setFurther((now) => {
      if (now?.after !== first) return now;
      if (!outcome.ok) return { ...before, state: 'failed' };
      const known = new Set([...first.people, ...before.people].map(({ id }) => id));
      return { after: first, people: [...before.people, ...outcome.data.people.filter(({ id }) => !known.has(id))], next: outcome.data.next, state: 'idle' };
    });
  }

  return { state: state.status, reload, typed, setTyped, people: first ? [...first.people, ...(added?.people ?? [])] : [], more: next === null ? null : (added?.state ?? 'idle'), showMore };
}
