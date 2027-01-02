import { useEffect, useRef, useState } from 'react';
import { Attachments, UNSENT_OWNER_TYPE, type UnsentFiles, noUnsentFiles, unsentIds, unsentProblem } from '@/components/attachments';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { randomId } from '@/lib/randomId';
import { useKeptInTab } from '@/lib/thisTab';
import { Button } from '@/components/ui/button';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { monthOf } from '@/modules/leave/leaveModel';
import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { loansApi } from './loansApi';
import {
  EMPTY_LOAN_FORM,
  type LoanFormErrors,
  type LoanFormValues,
  MAX_INSTALLMENTS,
  NOTE_MAX,
  monthlyPlan,
  installmentPlan,
  installmentsText,
  parseCount,
  payrollConflictKey,
  requestRefusal,
  requestedPayout,
  validateLoan,
  wayOf,
} from './loansModel';
import { Choice, InSight } from './ChangeFields';
import { Money, useMonthLabel } from './loansUi';
import { type RequestAttempt, type RequestDoubt, type SentRequest, isKeyReused, loansOf, lookForRequest } from './lostAnswer';
import { RequestPayout } from './RequestPayout';
import { ConsentQuestion } from './LoanConsent';
import type { EligibilityCheck, Loan, LoanPayoutChoice, LoanPreview } from './loanTypes';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

const SERVER_FIELD: Record<string, keyof LoanFormValues> = {
  employee_id: 'employee_id',
  principal: 'amount',
  installment_count: 'installments',
  monthly_amount: 'monthly',
  first_month: 'first_month',
  note: 'note',
  guarantor_names: 'guarantors',
  payout_way: 'payout_way',
  payout_due_on: 'payout_due_on',
  file_ids: 'files',
};

/** What a request takes of files. */
const FILES_MAX = 10;

const SERVER_CODE: Record<string, string> = {
  OUT_OF_RANGE: 'form.invalid',
  TOO_SMALL: 'request.error.monthlySmall',
  TOO_MANY_FOR_PRINCIPAL: 'request.error.tooMany',
  IN_THE_PAST: 'request.error.pastMonth',
  AFTER_EMPLOYMENT_END: 'request.error.afterEnd',
  INACTIVE: 'request.error.inactive',
  NOT_LINKED: 'request.error.notLinked',
  TOO_LONG: 'form.tooLong',
  LOCKED_MONTH: 'conflict.LOCKED_MONTH',
  REQUIRED: 'form.required',
};

/** Words of their own where the code alone says something else at another field. */
const AT_FIELD: Partial<Record<keyof LoanFormValues, Record<string, string>>> = {
  payout_way: { NOT_OFFERED: 'request.payout.wayGone', NOT_ALLOWED: 'request.payout.wayGone' },
  payout_due_on: { OUT_OF_RANGE: 'payout.dueRange' },
  files: { TOO_MANY: 'request.files.tooMany', NOT_FOUND: 'request.files.gone', NOT_UPLOADED: 'request.files.not_uploaded', HARMFUL: 'request.files.unusable', CHECK_FAILED: 'request.files.unusable' },
};

/** The employee stops typing for this long before the server is asked what the request would take. */
const PREVIEW_DELAY_MS = 500;

type Attempts = Record<string, RequestAttempt>;

/** What was sent, as it is typed. */
const typedOf = (sent: SentRequest): Partial<LoanFormValues> => ({
  amount: sarInputValue(sent.principal),
  first_month: sent.first_month,
  ...(sent.monthly_amount ? { by: 'amount', monthly: sarInputValue(sent.monthly_amount) } : { installments: String(sent.installment_count ?? '') }),
});

/**
 * Request a loan of one of the company's types that are offered: amount (SAR), number of monthly installments, first month,
 * note — with the installment plan shown as it is typed. `onBehalf` = HR files for an employee.
 * The request goes to approval at once (PENDING). When it takes more of the wage than the limit, the employee reads how
 * much and may give his consent: it belongs to exactly these values, and only his own request carries it (T-0228).
 * A request whose answer is not known outlives the dialog and the page: the next one for him starts with looking (q1029-7).
 * Who may decide about the payout also says how it is paid out, and when if by hand (T-0279 S3).
 */
export function RequestLoanDialog({
  onBehalf,
  ownId,
  employee,
  onClose,
  onDoubt,
  onCreated,
}: {
  onBehalf: boolean;
  /** The reader himself, when he asks for his own loan. */
  ownId?: string;
  /** Chosen before the dialog opened: the request is for him, shown by name and not changed here. */
  employee?: Pick<DirectoryEmployee, 'id' | 'full_name_ar' | 'full_name_en' | 'employee_code'>;
  onClose: () => void;
  /** It is closed without knowing whether the request is there: the list is read again. */
  onDoubt?: () => void;
  /** `changed`: the one that is there was sent first, and not as it was changed after. */
  onCreated: (loan: Loan, changed?: boolean) => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const currentMonth = monthOf(today);
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const pick = usePick();
  const employeeName = employee ? pick(employee.full_name_ar, employee.full_name_en) : '';
  const typeName = useLoanTypeName();
  const kept = useKeptInTab<Attempts>(onBehalf ? 'loan-requests' : 'my-loan-requests');
  /** By employee; the latest stands last. */
  const [attempts, setAttempts] = useState<Attempts>(() => kept.read() ?? {});
  /** Those an earlier dialog left open. */
  const [left] = useState(attempts);
  const [typed, setTyped] = useState<LoanFormValues>(() => {
    const whose = employee?.id ?? (onBehalf ? (Object.keys(attempts).at(-1) ?? '') : '');
    const last = attempts[onBehalf ? whose : (ownId ?? '')]?.sent.at(-1);
    return { ...EMPTY_LOAN_FORM, first_month: currentMonth, employee_id: whose, ...(last ? typedOf(last) : {}) };
  });
  /** The types are those of his legal entity, which the server knows; '' = nobody is chosen yet. */
  const borrower = onBehalf ? typed.employee_id : ownId;
  const types = useApiLoad(() => loansApi.types(client, { employee_id: borrower }), [client, borrower]);
  /** null = the first type on offer; '' = the chosen one is not taken any more, and he picks again. */
  const [picked, setPicked] = useState<string | null>(() => attempts[borrower ?? '']?.sent.at(-1)?.loan_type_id ?? null);
  const offered = types.state.status === 'ready' ? types.state.data.items.filter((type) => type.offered) : [];
  const type = picked === null ? offered[0] : offered.find(({ id }) => id === picked);
  const values: LoanFormValues = { ...typed, loan_type_id: type?.id ?? '', kind: type?.kind ?? 'LOAN' };
  const [errors, setErrors] = useState<LoanFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** A refusal from payroll (T-0164) said in words: PAYROLL_BUSY / LOCKED_MONTH. */
  const [conflict, setConflict] = useState<string | null>(null);
  /** The rules of the loan policy that stand against the request as a whole. */
  const [rules, setRules] = useState<string[]>([]);
  const [held, setHeld] = useState<UnsentFiles>(noUnsentFiles);
  const { can } = usePermissions();
  /** The payout of exactly this person and type, as the last preview answered it. */
  const [payout, setPayout] = useState<{ of: string; choice: LoanPayoutChoice | null } | null>(null);
  const payoutOf = `${borrower ?? ''}|${type?.id ?? ''}`;
  const choice = payout?.of === payoutOf ? payout.choice : null;
  /** What the last look found out about him; without one, a request that was left open is not known. */
  const [found, setFound] = useState<{ of: string; kind: RequestDoubt | null } | null>(null);
  const waits = attempts[borrower ?? ''];
  const doubt: RequestDoubt | null = found?.of === (borrower ?? '') ? found.kind : !waits ? null : waits.before ? 'unknown' : 'cannotRead';

  /** What is kept about one employee; null = nothing is open any more. */
  function remember(of: string, attempt: RequestAttempt | null) {
    const next = Object.fromEntries(Object.entries(kept.read() ?? {}).filter(([id]) => id !== of));
    if (attempt && attempt.sent.length > 0) next[of] = attempt;
    if (Object.keys(next).length > 0) kept.keep(next);
    else kept.drop();
    setAttempts(next);
  }

  const set = (key: keyof LoanFormValues, value: string) => setTyped((current) => ({ ...current, [key]: value }));
  const amount = parseSar(values.amount);
  const count = parseCount(installmentsText(values));
  const monthly = parseSar(values.monthly);
  const month = /^\d{4}-\d{2}$/.test(values.first_month);
  const byCount =
    amount && count && count <= MAX_INSTALLMENTS && month ? installmentPlan(amount, count, values.first_month) : [];

  const plan = values.by === 'count' ? byCount : amount && monthly && monthly <= amount && month ? monthlyPlan(amount, monthly, values.first_month) : [];

  // How it is paid out changes nothing of what the preview says, so the preview is asked without it.
  const body = validateLoan(values, { onBehalf, currentMonth }).body;
  const key = body ? JSON.stringify(body) : null;
  const [preview, setPreview] = useState<{ key: string; data: LoanPreview } | null>(null);
  const [agreedTo, setAgreedTo] = useState<string | null>(null);
  const shown = preview && preview.key === key && preview.data.consent_required ? preview.data : null;
  const asked = useRef({ client, body, payoutOf });
  useEffect(() => {
    asked.current = { client, body, payoutOf };
  });
  useEffect(() => {
    if (!key) return;
    let active = true;
    const timer = window.setTimeout(() => {
      const { client: api, body: now, payoutOf: of } = asked.current;
      if (!now) return;
      // A refusal here is said when the request is sent.
      void callApi(() => loansApi.preview(api, now)).then((outcome) => {
        if (!active || !outcome.ok) return;
        setPreview({ key, data: outcome.data });
        setPayout({ of, choice: outcome.data.payout ?? null });
      });
    }, PREVIEW_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [key]);

  async function submit() {
    const of = borrower ?? '';
    if (doubt === 'unknown' && waits) {
      setSaving(true);
      ended(of, await lookForRequest(client, borrower, waits));
      return false;
    }
    const { errors: next, body: written } = validateLoan(values, { onBehalf, currentMonth });
    const waiting = unsentProblem(held.files);
    const ids = unsentIds(held.files);
    if (waiting) next.files = `request.files.${waiting}`;
    else if (ids.length > FILES_MAX) next.files = 'request.files.tooMany';
    if (choice && wayOf(choice, values.payout_way) === 'OUTSIDE' && !values.payout_due_on) next.payout_due_on = 'form.required';
    setErrors(next);
    if (!written || Object.keys(next).length > 0) return true;
    const body = { ...written, ...requestedPayout(choice, values) };
    setSaving(true);
    setFailure(null);
    setConflict(null);
    setRules([]);
    let needed = preview?.key === key ? preview.data : null;
    if (!needed) {
      // Never sent before he could read that his consent is asked for, or how the loan would be paid out.
      const before = await callApi(() => loansApi.preview(client, written));
      if (!before.ok) {
        setSaving(false);
        return refused(before.failure);
      }
      needed = before.data;
      setPreview({ key: JSON.stringify(written), data: needed });
      const offers = needed.payout ?? null;
      setPayout({ of: payoutOf, choice: offers });
      if (offers && !choice) {
        setSaving(false);
        if (wayOf(offers, values.payout_way) !== 'OUTSIDE' || values.payout_due_on) return false;
        setErrors({ payout_due_on: 'request.payout.now' });
        return true;
      }
      if (needed.consent_required) {
        setSaving(false);
        requestAnimationFrame(() => document.getElementById('loan-consent')?.focus());
        return false;
      }
    }
    const consent = !onBehalf && needed.consent_required && agreedTo === key ? { consent: true } : {};
    let open: RequestAttempt | undefined = waits;
    if (!open) {
      // Without them a lost answer could never be looked up, so nothing is sent.
      const now = await loansOf(client, borrower);
      if (!now.ok) {
        setSaving(false);
        setFailure(now.failure);
        return false;
      }
      open = { key: randomId(), before: now.loans?.map(({ id }) => id) ?? null, sent: [] };
    }
    const mine: SentRequest = { principal: body.principal, first_month: body.first_month, loan_type_id: body.loan_type_id, installment_count: body.installment_count, monthly_amount: body.monthly_amount };
    const withMine = { ...open, sent: [...open.sent, mine] };
    // Before it is sent: the page may be left before the answer comes. In this dialog nothing is in doubt yet.
    setFound({ of, kind: null });
    remember(of, withMine);
    const outcome = await callApi(() => loansApi.request(client, { ...body, ...consent, idempotency_key: open.key, ...(ids.length > 0 ? { file_ids: ids } : {}) }));
    if (outcome.ok) {
      setSaving(false);
      remember(of, null);
      onCreated(outcome.data);
      return false;
    }
    const unsure = isUnsure(outcome.failure);
    const reused = isKeyReused(outcome.failure);
    if (!unsure) remember(of, open);
    if (reused) {
      // The first one is stored: it is shown, and this one is not sent under another key.
      const seen = await lookForRequest(client, borrower, open);
      if (seen.kind === 'saved') ended(of, { kind: 'saved', data: { ...seen.data, repeated: true }, changed: true });
      else if (seen.kind === 'unknown') ended(of, seen);
      else {
        setSaving(false);
        remember(of, null);
        setFound({ of, kind: seen.kind === 'cannotRead' ? 'takenUnseen' : 'taken' });
      }
      return false;
    }
    if (unsure || open.sent.length > 0) {
      // It may be there already: sent once more there would be two requests (q1029-1).
      const seen = await lookForRequest(client, borrower, unsure ? withMine : open);
      if (unsure || seen.kind === 'saved' || seen.kind === 'unknown') {
        ended(of, seen);
        return false;
      }
    }
    setSaving(false);
    return refused(outcome.failure, needed.checks);
  }

  function ended(of: string, seen: Awaited<ReturnType<typeof lookForRequest>>) {
    setSaving(false);
    if (seen.kind === 'saved') {
      remember(of, null);
      onCreated(seen.data, seen.changed);
    } else setFound({ of, kind: seen.kind });
  }

  /** The type is not taken any more: the list is read again, and nothing else is picked for him. */
  async function pickAgain() {
    setPicked('');
    const now = await callApi(() => loansApi.types(client, { employee_id: borrower }));
    if (now.ok) types.setData(now.data);
  }

  function refused(problem: ApiFailure, checks?: readonly EligibilityCheck[]): boolean {
    const policy = requestRefusal(problem, checks);
    const fields: LoanFormErrors = { ...policy.fields };
    if (fields.loan_type_id) void pickAgain();
    setRules(policy.rules);
    for (const detail of problem.details) {
      // One file of several: `file_ids[2]`.
      const field = SERVER_FIELD[detail.field.replace(/\[\d+\]$/, '')] ?? (detail.code === 'NOT_LINKED' ? 'amount' : undefined);
      if (field && !fields[field]) fields[field] = AT_FIELD[field]?.[detail.code] ?? SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    if (policy.rules.length > 0) return false;
    const conflictKey = payrollConflictKey(problem);
    if (conflictKey) setConflict(conflictKey);
    else setFailure(problem);
    return false;
  }

  const err = (key: keyof LoanFormValues) => (errors[key] ? t(errors[key]!) : undefined);
  const first = plan[0];
  const last = plan[plan.length - 1];

  return (
    <FormDialog
      title={employee ? t('request.titleForName', { name: employeeName }) : onBehalf ? t('request.titleFor') : t('request.title')}
      description={t('request.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={() => {
        if (doubt) onDoubt?.();
        onClose();
      }}
      onSubmit={submit}
      submitLabel={t(doubt === 'unknown' ? 'request.lost.look' : 'request.submit')}
      submitDisabled={doubt === 'taken' || doubt === 'takenUnseen' || (doubt !== 'unknown' && (types.state.status !== 'ready' || offered.length === 0))}
    >
      {onBehalf ? (
        <Field label={t('request.employee')} required error={err('employee_id')}>
          {(control) =>
            employee ? (
              <Input {...control} name="employee" readOnly className="bg-muted" value={`${employeeName} · ${employee.employee_code}`} />
            ) : (
              <EmployeeSelect
                control={control}
                // What was sent is for him: until it is known, the form stays his (q1029-9).
                disabled={saving || doubt === 'unknown'}
                employees={directory.list}
                value={values.employee_id}
                onChange={(id) => set('employee_id', id)}
                placeholder={t('request.pickEmployee')}
              />
            )
          }
        </Field>
      ) : null}
      <Field label={t('request.kind')} hint={type ? (type.description ?? t(`kindHint.${type.kind}`)) : undefined} required error={err('loan_type_id')}>
        {(control) => (
          <Select
            {...control}
            name="loan_type"
            // Before somebody is chosen the types would be those of nobody's legal entity.
            disabled={offered.length === 0 || (onBehalf && !typed.employee_id)}
            value={type?.id ?? ''}
            onChange={(event) => {
              setPicked(event.target.value);
              setErrors((before) => ({ ...before, loan_type_id: undefined }));
            }}
          >
            {type ? null : <option value="">{t(types.state.status === 'loading' ? 'request.typesLoading' : 'request.pickType')}</option>}
            {offered.map((one) => (
              <option key={one.id} value={one.id}>
                {typeName({ loan_type: one, kind: one.kind })}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {types.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('request.typesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={types.reload}>
            {t('request.typesRetry')}
          </Button>
        </InlineMessage>
      ) : types.state.status === 'ready' && offered.length === 0 ? (
        <InlineMessage role="status">{t('request.typesNone')}</InlineMessage>
      ) : null}
      <Field label={t('request.amount')} required error={err('amount')}>
        {(control) => <Input {...control} name="amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
      </Field>
      <Choice
        label={t('request.by.title')}
        name="plan_by"
        options={(['count', 'amount'] as const).map((key) => ({ key, label: t(`request.by.${key}`) }))}
        value={values.by}
        onChange={(by) => {
          set('by', by);
          setErrors((before) => ({ ...before, installments: undefined, monthly: undefined }));
        }}
      />
      {values.by === 'count' ? (
        <Field label={t('request.installments')} hint={t('request.installmentsHint', { max: MAX_INSTALLMENTS })} required error={err('installments')}>
          {(control) => (
            <Input
              {...control}
              name="installments"
              inputMode="numeric"
              dir="ltr"
              placeholder={values.kind === 'ADVANCE' ? '1' : undefined}
              value={values.installments}
              onChange={(event) => set('installments', event.target.value)}
            />
          )}
        </Field>
      ) : (
        <Field label={t('request.monthly')} hint={t('request.monthlyHint')} required error={err('monthly')}>
          {(control) => <Input {...control} name="monthly" inputMode="decimal" dir="ltr" value={values.monthly} onChange={(event) => set('monthly', event.target.value)} />}
        </Field>
      )}
      <Field label={t('request.firstMonth')} required error={err('first_month')}>
        {(control) => (
          <Input {...control} type="month" name="first_month" min={currentMonth} value={values.first_month} onChange={(event) => set('first_month', event.target.value)} />
        )}
      </Field>
      {choice ? (
        <RequestPayout
          choice={choice}
          way={wayOf(choice, values.payout_way)}
          due={values.payout_due_on}
          errors={{ way: err('payout_way'), due: err('payout_due_on') }}
          onWay={(way) => {
            set('payout_way', way);
            setErrors((before) => ({ ...before, payout_way: undefined, payout_due_on: undefined }));
          }}
          onDue={(day) => {
            set('payout_due_on', day);
            setErrors((before) => ({ ...before, payout_due_on: undefined }));
          }}
        />
      ) : onBehalf && (can(PERMISSION.loansDisburse) || can(PERMISSION.loansManage)) && payout?.of !== payoutOf ? (
        <p className="text-sm text-muted-foreground">{t('request.payout.later')}</p>
      ) : null}
      <Attachments
        ownerType={UNSENT_OWNER_TYPE}
        ownerId={held.owner}
        title={t('request.files.field')}
        help={`${t('request.files.optional')} ${t(onBehalf ? 'paper.audience' : 'paper.audienceMine')}`}
        error={err('files')}
        max={FILES_MAX}
        onFilesChange={(files) => {
          if (JSON.stringify(files) === JSON.stringify(held.files)) return;
          setHeld((before) => ({ ...before, files }));
          setErrors((before) => ({ ...before, files: undefined }));
        }}
      />
      <Field label={t('request.note')} hint={`${t('request.noteHint', { max: NOTE_MAX })}${onBehalf ? ` ${t('words.read')}` : ''}`} error={err('note')}>
        {(control) => <Input {...control} name="note" maxLength={NOTE_MAX} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
      <Field label={t('words.guarantors')} hint={`${t('words.guarantorsHint')}${onBehalf ? ` ${t('words.read')}` : ''}`} error={err('guarantors')}>
        {(control) => <Input {...control} name="guarantors" maxLength={NOTE_MAX} value={values.guarantors} onChange={(event) => set('guarantors', event.target.value)} />}
      </Field>
      <div aria-live="polite" className="rounded-card bg-muted p-3 text-sm">
        {first && last ? (
          <p>
            {t('request.plan', { count: plan.length, from: monthLabel(first.due_month), to: monthLabel(last.due_month) })}{' '}
            <Money halalas={first.amount} unit />
            {last.amount !== first.amount ? (
              <>
                {' '}
                {t('request.planLast')} <Money halalas={last.amount} unit />
              </>
            ) : null}
          </p>
        ) : (
          <p className="text-muted-foreground">{t('request.planEmpty')}</p>
        )}
      </div>
      <div aria-live="polite" className="empty:hidden">
        {shown ? (
          <ConsentQuestion preview={shown} own={!onBehalf} agreed={agreedTo === key} onAgree={(agreed) => setAgreedTo(agreed ? key : null)} />
        ) : null}
      </div>
      {rules.length > 0 ? (
        <InlineMessage tone="danger" role="alert">
          <p>{t('request.policy.title')}</p>
          <ul className="mt-1 flex list-disc flex-col gap-1 ps-5">
            {rules.map((rule) => (
              <li key={rule}>{t(rule)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      {waits && left[borrower ?? ''] ? <InlineMessage tone="info">{t('request.lost.notKept')}</InlineMessage> : null}
      {doubt ? (
        <InSight busy={saving}>{t(`request.lost.${doubt === 'moved' ? 'notSaved' : doubt}`)}</InSight>
      ) : null}
      {conflict ? (
        <InlineMessage tone="warning" role="alert">
          {t(conflict)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
