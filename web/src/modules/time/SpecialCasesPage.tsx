import { CircleCheckIcon, CircleMinusIcon, EllipsisVerticalIcon, MoonStarIcon, PlusIcon, UserCheckIcon } from 'lucide-react';
import { type FormEvent, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, CheckboxField, Notice } from '@/modules/approvals/approvalsUi';
import { scheduleApi } from './scheduleApi';
import type { FormErrors } from './scheduleModel';
import { EMPLOYEE_RULE_REASONS, type EmployeeRule, type EmployeeRuleReason } from './scheduleTypes';
import { ConfirmDialog, RefusalMessage, callNoContent, textareaClasses, useMessage } from './scheduleUi';
import { EmployeeSelect, useEmployeeDirectory } from './timeUi';
import { useScheduleTranslation } from './useScheduleTranslation';

const REASON_KEYS: Record<EmployeeRuleReason, string> = {
  SENIOR: 'special.reason.senior',
  FIELD: 'special.reason.field',
  ARRANGEMENT: 'special.reason.arrangement',
  OTHER: 'special.reason.other',
};

/** `/admin/time/special-cases` — exempt from punching or from attendance deductions, and Ramadan reduced hours, per employee and dates (spec ux/07 §6). */
export function SpecialCasesPage() {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const directory = useEmployeeDirectory();
  const [employee, setEmployee] = useState('');
  const rules = useApiLoad(() => scheduleApi.listRules(client, employee || undefined), [client, employee]);
  const [editing, setEditing] = useState<EmployeeRule | 'new' | null>(null);
  const [removing, setRemoving] = useState<EmployeeRule | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.timeExemptionManage);
  const name = (id: string) => directory.name(id) || t('common.unknownEmployee');

  const add = canManage ? (
    <Button type="button" onClick={() => setEditing('new')} className="w-full sm:w-auto">
      <PlusIcon aria-hidden="true" />
      {t('special.add')}
    </Button>
  ) : null;

  return (
    <>
      <PageHeader title={t('special.title')} subtitle={t('special.subtitle')} />
      <div className="mb-4 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="w-full sm:max-w-xs">
          <Field label={t('special.employee')}>
            {(control) => (
              <EmployeeSelect control={control} name="employee_filter" employees={directory.list} value={employee} onChange={setEmployee} placeholder={t('special.allEmployees')} />
            )}
          </Field>
        </div>
        {add}
      </div>
      <p className="mb-4 text-xs text-muted-foreground">
        {t('special.ramadanDates')}{' '}
        <Link href="/admin/settings" className="underline underline-offset-4">
          {t('special.ramadanDatesLink')}
        </Link>
      </p>
      <Notice text={notice} />
      {rules.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : rules.state.status === 'failed' ? (
        <ApiFailureState failure={rules.state.failure} onRetry={rules.reload} />
      ) : rules.state.data.items.length === 0 ? (
        <EmptyState icon={UserCheckIcon} title={t('special.emptyTitle')} description={t('special.empty')} action={add} />
      ) : (
        <section aria-label={t('special.caption')} className="overflow-hidden rounded-card border border-border bg-card">
          <div aria-hidden="true" className="hidden gap-4 bg-muted px-4 py-3 text-sm font-medium text-muted-foreground md:grid md:grid-cols-12">
            <span className="col-span-3">{t('special.col.employee')}</span>
            <span className="col-span-3">{`${t('special.col.exempt')} / ${t('special.noDeductions')} / ${t('special.col.ramadan')}`}</span>
            <span className="col-span-3">{`${t('special.col.from')} – ${t('special.col.to')}`}</span>
            <span className="col-span-3">{t('special.col.reason')}</span>
          </div>
          <ul className="divide-y divide-border">
            {rules.state.data.items.map((rule) => {
              const who = name(rule.employee_id);
              return (
                <li key={rule.id} aria-label={who} className="grid grid-cols-12 gap-x-3 gap-y-2 px-4 py-3 text-sm md:items-center md:gap-4">
                  <span className="col-span-10 font-medium md:col-span-3">{who}</span>
                  <span className="col-span-2 justify-self-end md:order-last md:col-span-1">
                    {canManage ? (
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button type="button" size="icon" variant="ghost" aria-label={t('special.menu', { name: who })}>
                            <EllipsisVerticalIcon aria-hidden="true" />
                          </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                          <DropdownMenuItem onSelect={() => setEditing(rule)}>{t('special.edit')}</DropdownMenuItem>
                          <DropdownMenuItem onSelect={() => setRemoving(rule)}>{t('special.delete')}</DropdownMenuItem>
                        </DropdownMenuContent>
                      </DropdownMenu>
                    ) : null}
                  </span>
                  <span className="col-span-12 flex flex-wrap gap-2 md:col-span-3">
                    <Badge tone={rule.punch_exempt ? 'info' : 'muted'} icon={rule.punch_exempt ? CircleCheckIcon : CircleMinusIcon}>
                      {`${t('special.exempt')}: ${rule.punch_exempt ? t('common.yes') : t('common.no')}`}
                    </Badge>
                    <Badge tone={rule.deduction_exempt ? 'info' : 'muted'} icon={rule.deduction_exempt ? CircleCheckIcon : CircleMinusIcon}>
                      {`${t('special.noDeductions')}: ${rule.deduction_exempt ? t('common.yes') : t('common.no')}`}
                    </Badge>
                    <Badge tone={rule.ramadan_reduced ? 'info' : 'muted'} icon={rule.ramadan_reduced ? MoonStarIcon : CircleMinusIcon}>
                      {`${t('special.ramadan')}: ${rule.ramadan_reduced ? t('common.yes') : t('common.no')}`}
                    </Badge>
                  </span>
                  <span className="col-span-12 md:col-span-3">
                    {t('common.range', {
                      from: dates.civil(rule.effective_from),
                      to: rule.effective_to ? dates.civil(rule.effective_to) : t('common.openEnded'),
                    })}
                  </span>
                  <span className="col-span-12 md:col-span-2">
                    {t(REASON_KEYS[rule.reason_code])}
                    {rule.reason_text ? <span className="block text-xs text-muted-foreground">{rule.reason_text}</span> : null}
                  </span>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {editing ? (
        <RuleDialog
          rule={editing === 'new' ? null : editing}
          directory={directory}
          name={name}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            setNotice(t('special.saved'));
            rules.reload();
          }}
        />
      ) : null}
      {removing ? (
        <ConfirmDialog
          title={t('special.deleteTitle')}
          confirmLabel={t('special.delete')}
          destructive
          onClose={() => setRemoving(null)}
          onConfirm={async () => {
            const failure = await callNoContent(() => scheduleApi.deleteRule(client, removing.id));
            if (failure) return failure;
            setRemoving(null);
            setNotice(t('special.deleted'));
            rules.reload();
            return null;
          }}
        >
          <p>{t('special.deleteConfirm', { name: name(removing.employee_id) })}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );
}

interface RuleForm {
  employee_id: string;
  punch_exempt: boolean;
  deduction_exempt: boolean;
  ramadan_reduced: boolean;
  effective_from: string;
  effective_to: string;
  reason_code: EmployeeRuleReason;
  reason_text: string;
}

function RuleDialog({
  rule,
  directory,
  name,
  onClose,
  onSaved,
}: {
  rule: EmployeeRule | null;
  directory: ReturnType<typeof useEmployeeDirectory>;
  name: (id: string) => string;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const message = useMessage();
  const formRef = useRef<HTMLFormElement>(null);
  const [form, setForm] = useState<RuleForm>(() => ({
    employee_id: rule?.employee_id ?? '',
    punch_exempt: rule?.punch_exempt ?? true,
    deduction_exempt: rule?.deduction_exempt ?? false,
    ramadan_reduced: rule?.ramadan_reduced ?? false,
    effective_from: rule?.effective_from ?? today,
    effective_to: rule?.effective_to ?? '',
    reason_code: rule?.reason_code ?? 'SENIOR',
    reason_text: rule?.reason_text ?? '',
  }));
  const [errors, setErrors] = useState<FormErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function update(patch: Partial<RuleForm>) {
    setForm((previous) => ({ ...previous, ...patch }));
  }

  function validate(): FormErrors {
    const found: FormErrors = {};
    if (!rule && !form.employee_id) found.employee_id = { key: 'special.err.required' };
    if (!form.punch_exempt && !form.deduction_exempt && !form.ramadan_reduced) found.flags = { key: 'special.err.oneFlag' };
    if (!form.effective_from) found.effective_from = { key: 'special.err.required' };
    if (form.effective_to && form.effective_from && form.effective_to < form.effective_from) found.effective_to = { key: 'special.err.toBeforeFrom' };
    const text = form.reason_text.trim();
    if ((form.reason_code === 'OTHER' && text.length === 0) || text.length > 200) found.reason_text = { key: 'special.err.text' };
    return found;
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const found = validate();
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) {
      // The first invalid field; the flags have no aria-invalid, so their first checkbox only when they are the
      // problem. (One selector list would match the checkbox first in document order, whatever is invalid.)
      requestAnimationFrame(() => {
        const form = formRef.current;
        const target =
          form?.querySelector<HTMLElement>('[aria-invalid="true"]') ?? (found.flags ? form?.querySelector<HTMLElement>('input[type="checkbox"]') : null);
        target?.focus();
      });
      return;
    }
    setSaving(true);
    const details = {
      punch_exempt: form.punch_exempt,
      deduction_exempt: form.deduction_exempt,
      ramadan_reduced: form.ramadan_reduced,
      effective_from: form.effective_from,
      effective_to: form.effective_to || null,
      reason_code: form.reason_code,
      reason_text: form.reason_text.trim() || null,
    };
    const outcome = await callApi(() =>
      rule ? scheduleApi.updateRule(client, rule.id, details) : scheduleApi.createRule(client, { employee_id: form.employee_id, ...details }),
    );
    setSaving(false);
    if (outcome.ok) onSaved();
    else setFailure(outcome.failure);
  }

  const error = (field: string) => (errors[field] ? message(errors[field]!) : undefined);

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{rule ? t('special.editTitle', { name: name(rule.employee_id) }) : t('special.addTitle')}</DialogTitle>
        <DialogDescription>{t('special.reason.help')}</DialogDescription>
        <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
          {Object.keys(errors).length > 0 ? (
            <InlineMessage tone="danger" role="alert">
              {t('special.err.summary')}
            </InlineMessage>
          ) : failure ? (
            <RefusalMessage failure={failure} />
          ) : null}
          {rule ? null : (
            <Field label={t('special.employee')} required error={error('employee_id')}>
              {(control) => (
                <EmployeeSelect control={control} employees={directory.list} value={form.employee_id} onChange={(employee_id) => update({ employee_id })} placeholder={t('special.chooseEmployee')} />
              )}
            </Field>
          )}
          <fieldset className="flex flex-col gap-1">
            <legend className="sr-only">{`${t('special.exempt')} / ${t('special.noDeductions')} / ${t('special.ramadan')}`}</legend>
            <CheckboxField name="punch_exempt" label={t('special.exempt')} checked={form.punch_exempt} onChange={(punch_exempt) => update(punch_exempt ? { punch_exempt, deduction_exempt: false } : { punch_exempt })} />
            <p className="text-xs text-muted-foreground">{t('special.exemptHelp')}</p>
            <CheckboxField name="deduction_exempt" label={t('special.noDeductions')} checked={form.deduction_exempt} onChange={(deduction_exempt) => update(deduction_exempt ? { deduction_exempt, punch_exempt: false } : { deduction_exempt })} />
            <p className="text-xs text-muted-foreground">{t('special.noDeductionsHelp')}</p>
            <CheckboxField name="ramadan_reduced" label={t('special.ramadan')} checked={form.ramadan_reduced} onChange={(ramadan_reduced) => update({ ramadan_reduced })} />
            <p className="text-xs text-muted-foreground">{t('special.ramadanHelp')}</p>
            {errors.flags ? <p className="text-xs font-medium text-danger-fg">{error('flags')}</p> : null}
          </fieldset>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label={t('special.from')} required error={error('effective_from')}>
              {(control) => <Input {...control} name="effective_from" type="date" dir="ltr" value={form.effective_from} onChange={(event) => update({ effective_from: event.target.value })} />}
            </Field>
            <Field label={t('special.to')} hint={t('special.toHint')} error={error('effective_to')}>
              {(control) => <Input {...control} name="effective_to" type="date" dir="ltr" min={form.effective_from || undefined} value={form.effective_to} onChange={(event) => update({ effective_to: event.target.value })} />}
            </Field>
          </div>
          <Field label={t('special.reason.label')} required>
            {(control) => (
              <Select {...control} name="reason_code" value={form.reason_code} onChange={(event) => update({ reason_code: event.target.value as EmployeeRuleReason })}>
                {EMPLOYEE_RULE_REASONS.map((reason) => (
                  <option key={reason} value={reason}>
                    {t(REASON_KEYS[reason])}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('special.reason.text')} required={form.reason_code === 'OTHER'} hint={t('special.reason.help')} error={error('reason_text')}>
            {(control) => (
              <textarea {...control} name="reason_text" rows={2} maxLength={200} className={textareaClasses} value={form.reason_text} onChange={(event) => update({ reason_text: event.target.value })} />
            )}
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" disabled={saving}>
              {saving ? t('common.saving') : t('patterns.save.do')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
