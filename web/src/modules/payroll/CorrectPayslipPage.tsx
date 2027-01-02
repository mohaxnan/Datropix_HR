import { PencilIcon, PlusIcon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import {
  type Draft,
  EMPTY_DRAFT,
  OTHER_START,
  SHEET_CODES,
  type TypedValue,
  type ValueUnit,
  addable,
  allByHand,
  inputOf,
  isChangedLine,
  isUnsure,
  mayCorrect,
  parseValue,
  refusalOf,
  runInTheWay,
  standing,
  toBody,
  unitOf,
  valueOf,
  withKept,
  withStart,
  withTyped,
  withoutRefused,
  withoutTyped,
} from './correctionModel';
import { DifferenceSentence, Quantity } from './correctionUi';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import { formatHours, formatSar } from './payrollModel';
import type { PayrollRun, PayslipCorrection, PayslipCorrectionLine, PayslipCorrectionPreview } from './payrollTypes';
import { Sar, moneyClasses, tdClasses, thClasses, useLineLabel } from './payrollUi';
import { RiyalText } from './RiyalText';
import { runSheetPath } from './sheetLinks';
import { usePayrollTranslation } from './usePayrollTranslation';

const REASON = { min: 10, max: 500 };

/**
 * `/payroll/runs/<run>/payslips/<employee>/correct` (T-0203): the locked payslip stays as it is; beside it HR
 * finds the right values, sees paid, right and difference, and saves exactly what was shown.
 */
export function CorrectPayslipPage({ runId, employeeId }: { runId: string; employeeId: string }) {
  const client = useApiClient();
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  const before = useApiLoad(() => payrollApi.corrections(client, runId, employeeId), [client, runId, employeeId]);
  if (run.state.status === 'loading' || before.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  if (before.state.status === 'failed') return <ApiFailureState failure={before.state.failure} onRetry={before.reload} />;
  return <CorrectionForm run={run.state.data} employeeId={employeeId} before={before.state.data.items} />;
}

function CorrectionForm({ run, employeeId, before }: { run: PayrollRun; employeeId: string; before: readonly PayslipCorrection[] }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const today = useTodayCivilDate();
  // The preview needs the managing right only; storing needs the amounts right too (T-0244 S3).
  const mayStore = mayCorrect(usePermissions());
  const [draft, setDraft] = useState<Draft>(EMPTY_DRAFT);
  const preview = useApiLoad(() => payrollApi.previewCorrection(client, run.id, employeeId, toBody(draft)), [client, run.id, employeeId, draft]);
  /** The last answer stays on screen while the next one is calculated. */
  const [shown, setShown] = useState<PayslipCorrectionPreview | null>(null);
  const loading = preview.state.status === 'loading';
  const failed = preview.state.status === 'failed' ? preview.state.failure : null;
  useEffect(() => {
    if (preview.state.status === 'ready') setShown(preview.state.data);
  }, [preview.state]);

  const [editing, setEditing] = useState<PayslipCorrectionLine | 'new' | null>(null);
  const [reason, setReason] = useState('');
  const [consent, setConsent] = useState('');
  const [errors, setErrors] = useState<{ reason?: string; consent?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [moved, setMoved] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  const payslipPath = PAYROLL_PATHS.payslip(run.id, employeeId);
  const person = directory.byId.get(employeeId);
  const name = person ? pick(person.full_name_ar, person.full_name_en) : t('common.unknownEmployee');
  const previous = standing(before);
  const refused = refusalOf(failed) ?? refusalOf(failure);
  const inTheWay = runInTheWay(failed) ?? runInTheWay(failure);
  const without = withoutRefused(draft, failed) ?? withoutRefused(draft, failure);
  const otherStart = refused ? OTHER_START[refused] : undefined;

  function change(next: Draft) {
    setDraft(next);
    setMoved(false);
    setFailure(null);
  }

  /** It was stored although no answer came: there is a new correction with this reason. */
  async function arrived(): Promise<boolean> {
    const now = await callApi(() => payrollApi.corrections(client, run.id, employeeId));
    const known = new Set(before.map(({ id }) => id));
    return now.ok && now.data.items.some((one) => !known.has(one.id) && one.reason === reason.trim());
  }

  async function save() {
    if (!shown || loading) return;
    const next: typeof errors = {};
    const length = [...reason.trim()].length;
    if (length < REASON.min || length > REASON.max) next.reason = 'fix.reasonLength';
    if (shown.consent_required && !consent) next.consent = 'fix.consentNeeded';
    else if (shown.consent_required && consent > today) next.consent = 'fix.consentFuture';
    setErrors(next);
    if (Object.keys(next).length > 0) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    setFailure(null);
    setMoved(false);
    const outcome = await callApi(() =>
      payrollApi.createCorrection(client, run.id, employeeId, {
        draft: toBody(draft),
        check: shown.check,
        reason: reason.trim(),
        consent_on: shown.consent_required ? consent : null,
      }),
    );
    if (outcome.ok || (isUnsure(outcome.failure) && (await arrived()))) {
      navigate(`${payslipPath}?corrected=1`, { replace: true });
      return;
    }
    setSaving(false);
    const { details } = outcome.failure;
    if (details.some(({ code }) => code === 'CHANGED')) {
      setMoved(true);
      preview.reload();
    } else if (details.some(({ field }) => field === 'consent_on')) setErrors({ consent: 'fix.consentNeeded' });
    else if (details.some(({ field }) => field === 'reason')) setErrors({ reason: 'fix.reasonLength' });
    else setFailure(outcome.failure);
  }

  const header = (
    <>
      <PageHeader title={t('fix.title', { name })} subtitle={t('fix.subtitle', { month: monthLabel(run.month) })} />
      <p className="mb-4 text-sm">
        <Link href={payslipPath} className="text-primary underline-offset-4 hover:underline">
          {t('fix.back')}
        </Link>
      </p>
    </>
  );

  if (refused === 'OWN_PAYSLIP' || refused === 'NOT_LOCKED') {
    return (
      <>
        {header}
        <InlineMessage tone="warning" role="status">
          {t(`fix.refused.${refused}`)}
        </InlineMessage>
      </>
    );
  }

  const fromSheet = shown?.attendance.from_sheet ?? false;
  const around = { start: draft.start, fromSheet, overtimeByHand: shown ? allByHand(shown) : false };
  const more = shown ? addable(shown.figures.lines, around) : [];

  return (
    <>
      {header}
      <div className="flex max-w-4xl flex-col gap-6">
        <InlineMessage tone="info">
          <p>{t('fix.about')}</p>
          <p className="mt-1">{t('fix.noTransfer')}</p>
        </InlineMessage>
        {previous ? <InlineMessage tone="warning">{t('fix.previous', { n: previous.seq })}</InlineMessage> : null}

        <fieldset className="flex flex-col gap-2" disabled={saving}>
          <legend className="mb-2 font-semibold">{t('fix.startTitle')}</legend>
          {(['DATA', 'PAID'] as const).map((start) => (
            <label key={start} className="flex items-start gap-3 rounded-card border border-border p-3 text-sm">
              <input
                type="radio"
                name="start"
                className="mt-1 size-4 accent-primary"
                checked={draft.start === start}
                onChange={() => change(withStart(draft, start))}
              />
              <span>
                <span className="block font-medium">{t(`fix.start.${start}`)}</span>
                <span className="block text-muted-foreground">{t(`fix.startHelp.${start}`)}</span>
              </span>
            </label>
          ))}
        </fieldset>

        {refused ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t(`fix.refused.${refused}`, { month: inTheWay ? monthLabel(inTheWay.month) : '', status: inTheWay ? t(`status.${inTheWay.status}`, { defaultValue: '' }) : '' })}</p>
            {otherStart && otherStart !== draft.start ? (
              <Button type="button" size="sm" variant="outline" className="mt-2" onClick={() => change(withStart(draft, otherStart))}>
                {t(`fix.start.${otherStart}`)}
              </Button>
            ) : null}
            {without ? (
              <Button type="button" size="sm" variant="outline" className="mt-2" onClick={() => change(without)}>
                {t(refused === 'MOVES_WITH_DAYS_BY_HAND' ? 'fix.unkeep' : 'fix.withoutDays')}
              </Button>
            ) : null}
          </InlineMessage>
        ) : failed ? (
          <ApiFailureState failure={failed} onRetry={preview.reload} headingLevel={2} />
        ) : null}

        {!shown && loading ? <LoadingState lines={6} /> : null}
        {shown && !failed ? (
          <section aria-labelledby="fix-values" aria-busy={loading || undefined} className="flex flex-col gap-3">
            <h2 id="fix-values" className="font-semibold">
              {t('fix.valuesTitle')}
            </h2>
            <p className="text-sm text-muted-foreground">
              {t('fix.elsewhere')}{' '}
              <Link href={PEOPLE_PATHS.employee(employeeId)} className="text-primary underline underline-offset-4">
                {t('fix.employeeFile')}
              </Link>
            </p>
            <SheetNote preview={shown} run={run} />
            {(shown.attendance.days_settled_outside ?? []).length > 0 ? <InlineMessage>{t('fix.sheet.settledOutside', { days: shown.attendance.days_settled_outside!.map((day) => dates.civil(day)).join(t('common.comma')) })}</InlineMessage> : null}
            <ByHandNote preview={shown} />
            {shown.late_minutes_changed ? <InlineMessage tone="warning">{t('fix.lateChanged')}</InlineMessage> : null}
            {shown.insurance_fact_changed ? <InlineMessage tone="info">{t('fix.insuranceFact')}</InlineMessage> : null}
            <Values
              preview={shown}
              draft={draft}
              busy={loading || saving}
              onType={setEditing}
              onUntype={(code) => change(withoutTyped(draft, code))}
              onKeep={(code, kept) => change(withKept(draft, code, kept))}
            />
            {more.length > 0 ? (
              <Button type="button" variant="outline" className="self-start" disabled={loading || saving} onClick={() => setEditing('new')}>
                <PlusIcon aria-hidden="true" />
                {t('fix.add')}
              </Button>
            ) : null}
            <p role="status" className="sr-only">
              {loading ? t('fix.calculating') : null}
            </p>
          </section>
        ) : null}

        {shown && !failed && !shown.changed ? (
          <InlineMessage tone="info" role="status">
            {t('fix.same')}
          </InlineMessage>
        ) : null}
        {shown && !failed && shown.changed ? (
          <form
            ref={formRef}
            noValidate
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
          >
            <Result preview={shown} />
            {moved ? (
              <InlineMessage tone="warning" role="alert">
                {t('fix.moved')}
              </InlineMessage>
            ) : null}
            <Field label={t('fix.reason')} hint={t('fix.reasonHint')} required error={errors.reason ? t(errors.reason, REASON) : undefined}>
              {(control) => (
                <textarea
                  {...control}
                  name="reason"
                  className="min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
                  rows={3}
                  maxLength={REASON.max}
                  value={reason}
                  disabled={saving}
                  onChange={({ target }) => {
                    setReason(target.value);
                    setErrors(({ consent: other }) => (other ? { consent: other } : {}));
                  }}
                />
              )}
            </Field>
            {shown.consent_required ? (
              <Field
                label={t('fix.consent')}
                hint={t('fix.consentHint')}
                required
                error={errors.consent ? t(errors.consent) : undefined}
                className="max-w-sm"
              >
                {(control) => (
                  <Input
                    {...control}
                    type="date"
                    max={today}
                    value={consent}
                    disabled={saving}
                    onChange={({ target }) => {
                      setConsent(target.value);
                      setErrors(({ reason: other }) => (other ? { reason: other } : {}));
                    }}
                  />
                )}
              </Field>
            ) : null}
            {failure && !refused ? <SaveFailureMessage failure={failure} denied={t('amountsRight.deniedBoth')} /> : null}
            {failure && isUnsure(failure) ? <p className="text-sm">{t('fix.unsure')}</p> : null}
            {mayStore ? null : <p className="text-sm text-muted-foreground">{t('amountsRight.noRightBoth')}</p>}
            <div className="flex flex-wrap gap-2">
              <Button type="submit" disabled={saving || loading || !mayStore}>
                {saving ? t('fix.saving') : t('fix.save')}
              </Button>
              <Button asChild variant="outline">
                <Link href={payslipPath}>{t('fix.leave')}</Link>
              </Button>
            </div>
          </form>
        ) : null}
      </div>
      {editing && shown ? (
        <ValueDialog
          line={editing === 'new' ? null : editing}
          codes={more}
          unitFor={(code) => unitOf(code, around)}
          onClose={() => setEditing(null)}
          onValue={(value) => {
            setEditing(null);
            change(withTyped(draft, value));
          }}
        />
      ) : null}
    </>
  );
}

/** The payslip was paid from the confirmed sheet: a day that changed is settled there, and how many wait (T-0149). */
function SheetNote({ preview: { attendance }, run }: { preview: PayslipCorrectionPreview; run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  if (!attendance.from_sheet) return null;
  const waiting = attendance.differences_waiting;
  return (
    <InlineMessage tone={waiting > 0 ? 'warning' : 'info'}>
      <p className="font-semibold">{t('fix.sheet.title')}</p>
      <p className="mt-1">{t('fix.sheet.text')}</p>
      {waiting > 0 ? <p className="mt-1">{t('fix.sheet.waiting', { count: waiting })}</p> : null}
      {attendance.differences_added > 0 ? <p className="mt-1">{t('fix.sheet.added', { count: attendance.differences_added })}</p> : null}
      <p className="mt-2">
        <Link href={runSheetPath(run)} className="font-medium underline underline-offset-4">
          {t('fix.sheet.open')}
        </Link>
      </p>
    </InlineMessage>
  );
}

/** Overtime paid by hand outside the run: shown, and never part of a correction (T-0280 S3o). */
function ByHandNote({ preview }: { preview: PayslipCorrectionPreview }) {
  const { t } = usePayrollTranslation();
  const { overtime_by_hand: one, overtime_by_hand_changed: changed } = preview;
  if (!one && !changed) return null;
  return (
    <InlineMessage tone={changed ? 'warning' : 'info'}>
      <p>{one ? <RiyalText>{t('fix.byHand.text', { hours: t('payslip.hours', { h: formatHours(one.minutes ?? 0) }), amount: formatSar(one.amount) })}</RiyalText> : t('fix.byHand.none')}</p>
      {one && !allByHand(preview) && !preview.attendance.from_sheet ? <p className="mt-1">{t('fix.byHand.typeRest')}</p> : null}
      {changed ? <p className="mt-1">{t('fix.byHand.changed')}</p> : null}
    </InlineMessage>
  );
}

/** Paid, right and difference of every line; the changed ones first, the others folded. */
function Values({
  preview,
  draft,
  busy,
  onType,
  onUntype,
  onKeep,
}: {
  preview: PayslipCorrectionPreview;
  draft: Draft;
  busy: boolean;
  onType: (line: PayslipCorrectionLine) => void;
  onUntype: (code: string) => void;
  onKeep: (code: string, kept: boolean) => void;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const wide = useIsWide();
  const around = { start: draft.start, fromSheet: preview.attendance.from_sheet, overtimeByHand: allByHand(preview) };
  const typed = new Set(draft.typed.map(({ code }) => code));
  const kept = new Set(draft.keep);
  // A line HR touched stays in view, also when it is as it was paid.
  const inView = (line: PayslipCorrectionLine) => isChangedLine(line) || typed.has(line.code) || kept.has(line.code);
  const { lines } = preview.figures;
  const first = lines.filter(inView);
  const rest = lines.filter((line) => !inView(line));

  const actions = (line: PayslipCorrectionLine): ReactNode => {
    const label = lineLabel(line);
    const unit = unitOf(line.code, around);
    const isTyped = typed.has(line.code);
    const button = (text: string, icon: ReactNode, onClick: () => void) => (
      <Button type="button" size="sm" variant="outline" disabled={busy} aria-label={`${text}: ${label}`} onClick={onClick}>
        {icon}
        {text}
      </Button>
    );
    return (
      <span className="flex flex-wrap gap-2">
        {unit ? button(t(isTyped ? 'fix.retype' : 'fix.type'), <PencilIcon aria-hidden="true" />, () => onType(line)) : null}
        {isTyped ? button(t('fix.untype'), <Undo2Icon aria-hidden="true" />, () => onUntype(line.code)) : null}
        {draft.start === 'DATA' && !isTyped && kept.has(line.code)
          ? button(t('fix.unkeep'), <Undo2Icon aria-hidden="true" />, () => onKeep(line.code, false))
          : null}
        {draft.start === 'DATA' && !isTyped && !kept.has(line.code) && isChangedLine(line)
          ? button(t('fix.keep'), <Undo2Icon aria-hidden="true" />, () => onKeep(line.code, true))
          : null}
        {!unit && preview.attendance.from_sheet && SHEET_CODES.includes(line.code) ? (
          <span className="text-xs text-muted-foreground">{t('fix.sheet.line')}</span>
        ) : null}
      </span>
    );
  };

  const mark = (line: PayslipCorrectionLine) => (
    <span className="block text-xs font-normal text-muted-foreground">
      {t(`fix.kind.${line.kind}`)}
      {typed.has(line.code) ? ` · ${t('fix.typed')}` : kept.has(line.code) ? ` · ${t('fix.kept')}` : ''}
    </span>
  );
  const difference = (line: PayslipCorrectionLine) => (line.difference === 0 ? '—' : <Sar halalas={line.difference} signed />);

  /** On a phone one card per line: the buttons of a table would be off the screen. */
  const cards = (rows: readonly PayslipCorrectionLine[], caption: string) => (
    <ul aria-label={caption} className="flex flex-col gap-3">
      {rows.map((line) => (
        <li key={`${line.kind}-${line.code}`} className="flex flex-col gap-3 rounded-card border border-border bg-card p-3 text-sm">
          <div className="font-medium">
            {lineLabel(line)}
            {mark(line)}
          </div>
          <dl className="grid grid-cols-3 gap-2">
            <div>
              <dt className="text-xs text-muted-foreground">{t('fix.col.paid')}</dt>
              <dd>
                <Sar halalas={line.wrong_amount} />
                <Quantity value={line.wrong_quantity} exact={line.wrong_quantity_x100} unit={line.unit} />
              </dd>
            </div>
            <div>
              <dt className="text-xs text-muted-foreground">{t('fix.col.right')}</dt>
              <dd className={cn(isChangedLine(line) && 'font-semibold')}>
                <Sar halalas={line.right_amount} />
                <Quantity value={line.right_quantity} exact={line.right_quantity_x100} unit={line.unit} />
              </dd>
            </div>
            <div>
              <dt className="text-xs text-muted-foreground">{t('fix.col.difference')}</dt>
              <dd>{difference(line)}</dd>
            </div>
          </dl>
          {actions(line)}
        </li>
      ))}
    </ul>
  );

  const table = (rows: readonly PayslipCorrectionLine[], caption: string) => !wide ? cards(rows, caption) : (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('fix.col.line')}</th>
            <th scope="col" className={moneyClasses}>{t('fix.col.paid')}</th>
            <th scope="col" className={moneyClasses}>{t('fix.col.right')}</th>
            <th scope="col" className={moneyClasses}>{t('fix.col.difference')}</th>
            <th scope="col" className={thClasses}>{t('fix.col.actions')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((line) => (
            <tr key={`${line.kind}-${line.code}`} className="border-t border-border">
              <th scope="row" className={thClasses}>
                {lineLabel(line)}
                {mark(line)}
              </th>
              <td className={moneyClasses}>
                <Sar halalas={line.wrong_amount} />
                <Quantity value={line.wrong_quantity} exact={line.wrong_quantity_x100} unit={line.unit} />
              </td>
              <td className={cn(moneyClasses, isChangedLine(line) && 'font-semibold')}>
                <Sar halalas={line.right_amount} />
                <Quantity value={line.right_quantity} exact={line.right_quantity_x100} unit={line.unit} />
              </td>
              <td className={moneyClasses}>{difference(line)}</td>
              <td className={tdClasses}>{actions(line)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );

  return (
    <>
      {first.length > 0 ? table(first, t('fix.changedLines')) : null}
      {rest.length > 0 ? (
        <details open={first.length === 0 || undefined}>
          <summary className="cursor-pointer py-2 text-sm font-medium">{t('fix.otherLines', { n: rest.length })}</summary>
          {table(rest, t('fix.sameLines'))}
        </details>
      ) : null}
      <p className="text-xs text-muted-foreground">{t('fix.differenceHelp')}</p>
    </>
  );
}

/** The three totals, what the difference means for him and which run settles it. */
function Result({ preview: { figures, waits_for } }: { preview: PayslipCorrectionPreview }) {
  const { t } = usePayrollTranslation();
  const totals = [
    { label: 'fix.net.paid', amount: figures.wrong_net, signed: false },
    { label: 'fix.net.right', amount: figures.right_net, signed: false },
    { label: 'fix.net.difference', amount: figures.net_difference, signed: true },
  ];
  return (
    <section aria-label={t('fix.result')} className="flex flex-col gap-3 rounded-card border border-border bg-muted p-4 text-sm">
      <dl className="grid gap-3 sm:grid-cols-3">
        {totals.map(({ label, amount, signed }) => (
          <div key={label}>
            <dt className="text-xs text-muted-foreground">{t(label)}</dt>
            <dd className={cn('font-semibold', signed && 'text-lg')}>
              <Sar halalas={amount} unit signed={signed} />
            </dd>
          </div>
        ))}
      </dl>
      <p className="font-medium">
        <DifferenceSentence amount={figures.net_difference} />
      </p>
      {waits_for ? <p>{t(`fix.waits.${waits_for}`)}</p> : null}
      {figures.net_difference < 0 ? <p>{t('fix.takenBackHow')}</p> : null}
      {figures.employer_difference !== 0 ? (
        <p>
          {t('fix.employer')} <Sar halalas={figures.employer_difference} unit signed />. {t('fix.employerHelp')}
        </p>
      ) : null}
    </section>
  );
}

/** The right value of one line, or of a line the payslip does not have yet. */
function ValueDialog({
  line,
  codes,
  unitFor,
  onClose,
  onValue,
}: {
  /** Null: HR chooses one of `codes`. */
  line: PayslipCorrectionLine | null;
  codes: readonly string[];
  unitFor: (code: string) => ValueUnit | null;
  onClose: () => void;
  onValue: (value: TypedValue) => void;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const [code, setCode] = useState(line?.code ?? '');
  const unit = code ? unitFor(code) : null;
  const now = line && unit ? valueOf(line, unit) : null;
  const [text, setText] = useState(() => (unit && now !== null ? inputOf(unit, now) : ''));
  const half = unit === 'DAYS' && line?.right_quantity_x100 != null ? t('fix.wholeDays', { days: t('payslip.days', { count: line.right_quantity_x100 / 100 }) }) : null;
  const [errors, setErrors] = useState<{ code?: string; value?: string }>({});

  function submit() {
    if (!code || !unit) {
      setErrors({ code: 'form.required' });
      return true;
    }
    const value = parseValue(unit, text);
    // Zero for a line that is not there would change nothing.
    if (value === null || (value === 0 && !line)) {
      setErrors({ value: `fix.valueError.${unit}` });
      return true;
    }
    onValue({ code, unit, value });
    return false;
  }

  return (
    <FormDialog
      title={line ? t('fix.typeTitle', { name: lineLabel(line) }) : t('fix.addTitle')}
      description={t(line ? 'fix.typeAbout' : 'fix.addAbout')}
      saving={false}
      failure={null}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('fix.useValue')}
    >
      {line ? null : (
        <Field label={t('fix.whichLine')} required error={errors.code ? t(errors.code) : undefined}>
          {(control) => (
            <Select
              {...control}
              value={code}
              onChange={({ target }) => {
                setCode(target.value);
                setText('');
                setErrors({});
              }}
            >
              <option value="">{t('fix.pickLine')}</option>
              {codes.map((one) => (
                <option key={one} value={one}>
                  {lineLabel(one)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      {unit ? (
        <Field
          label={<RiyalText>{t(`fix.value.${unit}`)}</RiyalText>}
          hint={line ? `${half ?? t(`fix.valueHint.${unit}`)} ${t('fix.zeroHint')}` : t(`fix.valueHint.${unit}`)}
          required
          error={errors.value ? t(errors.value) : undefined}
        >
          {(control) => (
            <Input
              {...control}
              dir="ltr"
              inputMode={unit === 'MINUTES' ? 'text' : 'decimal'}
              value={text}
              onChange={({ target }) => {
                setText(target.value);
                setErrors({});
              }}
            />
          )}
        </Field>
      ) : null}
    </FormDialog>
  );
}
