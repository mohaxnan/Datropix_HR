import { SaveIcon } from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { eosApi } from './eosApi';
import {
  type ExitLinesErrors,
  type ExitLinesValues,
  confirmedOtherAmounts,
  exitAmountsChanged,
  exitLinesDirty,
  exitLinesFormOf,
  exitLinesOf,
  exitLinesServerErrors,
  isNotDraft,
  validateExitLines,
} from './eosModel';
import type { Settlement } from './eosTypes';
import { Money } from './eosUi';
import { useEosTranslation } from './useEosTranslation';

/**
 * The exit lines of a settlement (T-0152 S2): the worker's notice debt, the notice pay and the Art. 77 compensation,
 * each with the server's amount and how it was reached. On a DRAFT, HR confirms what the server never does alone:
 * deduct the debt, both amounts are due, the amount the contract fixes. Everybody else reads. Not printed: the
 * printed settlement carries the lines (EosBreakdown).
 */
export function EosExitLinesSection({
  settlement,
  editable,
  outdated,
  headingRef,
  onSaved,
  onNotDraft,
  onDirtyChange,
}: {
  settlement: Settlement;
  editable: boolean;
  /** The amounts on the screen are not today's: nothing is confirmed here before a recalculation. */
  outdated: boolean;
  headingRef: RefObject<HTMLHeadingElement | null>;
  /** `changed`: the server confirmed other amounts than the ones that were on the screen. */
  onSaved: (settlement: Settlement, changed: boolean) => void;
  onNotDraft: () => Promise<void>;
  onDirtyChange: (dirty: boolean) => void;
}) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const titleId = useId();
  const form = useRef<HTMLFormElement>(null);
  const [values, setValues] = useState<ExitLinesValues>(() => exitLinesFormOf(settlement));
  const [errors, setErrors] = useState<ExitLinesErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [changed, setChanged] = useState(false);
  const s = settlement;
  const { owed, pay, compensation, unlawful, both } = exitLinesOf(s);
  const line = s.lines.find((candidate) => candidate.code === 'ART_77_COMPENSATION');
  const canConfirm = editable && (owed > 0 || both || unlawful);
  const showForm = canConfirm && !outdated;
  const dirty = showForm && exitLinesDirty(s, values);

  useEffect(() => {
    onDirtyChange(dirty);
    return () => onDirtyChange(false);
  }, [dirty, onDirtyChange]);

  function showErrors(next: ExitLinesErrors) {
    setErrors(next);
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  async function save() {
    const { errors: next, body } = validateExitLines(s, values);
    if (!body) {
      showErrors(next);
      return;
    }
    setErrors({});
    setSaving(true);
    setFailure(null);
    setChanged(false);
    const outcome = await callApi(() => eosApi.resolveExitLines(client, s.id, body));
    if (outcome.ok) {
      setSaving(false);
      onSaved(outcome.data, confirmedOtherAmounts(s, body, outcome.data));
      return;
    }
    if (isNotDraft(outcome.failure)) await onNotDraft();
    setSaving(false);
    const fields = exitLinesServerErrors(outcome.failure.details);
    if (fields) showErrors(fields);
    else if (exitAmountsChanged(outcome.failure)) setChanged(true);
    else if (!isNotDraft(outcome.failure)) setFailure(outcome.failure);
  }

  const noticeReason = s.exit ? (
    <>
      {t('exitLines.noticeReason', { required: s.exit.notice_required_days, given: s.exit.notice_given_days, missing: s.exit.notice_shortfall_days })}{' '}
      <Money halalas={s.exit.wage_base} unit />
    </>
  ) : null;

  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 print:hidden">
      <h2 id={titleId} ref={headingRef} tabIndex={-1} className="text-base font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('exitLines.title')}
      </h2>
      {owed > 0 || pay > 0 || compensation > 0 ? (
        <>
          <p className="text-sm text-muted-foreground">{canConfirm ? t('exitLines.hint') : t('exitLines.readOnlyHint')}</p>
          <ul className="divide-y divide-border text-sm">
            {owed > 0 ? (
              <Line title={t('exitLines.owed')} amount={owed} state={s.notice_owed_confirmed ? t('exitLines.deducted') : t('exitLines.notDeducted')}>
                {noticeReason}
              </Line>
            ) : null}
            {pay > 0 ? (
              <Line title={t('exitLines.pay')} amount={pay} state={t('exitLines.added')}>
                {noticeReason}
              </Line>
            ) : null}
            {compensation > 0 ? (
              <Line title={t('exitLines.compensation')} amount={compensation} state={t('exitLines.added')}>
                {line?.rate ? t(`exitLines.basis.${line.rate}`, { n: line.quantity ?? 0, defaultValue: line.rate }) : null}
                {line?.wage_base ? <> <Money halalas={line.wage_base} unit /></> : null}
              </Line>
            ) : null}
          </ul>
        </>
      ) : (
        <InlineMessage tone="info">{t('exitLines.none')}</InlineMessage>
      )}
      {s.exit?.released_by_consent ? <p className="text-sm text-muted-foreground">{t('exitLines.released')}</p> : null}
      {s.warnings.includes('NOTICE_OWED_NOT_DEDUCTED') ? <InlineMessage tone="warning">{t('exitLines.owedWarning')}</InlineMessage> : null}
      {both && !s.notice_and_compensation_confirmed ? <InlineMessage tone="warning">{t('exitLines.bothWarning')}</InlineMessage> : null}
      {both && s.notice_and_compensation_confirmed ? <InlineMessage tone="info">{t('exitLines.bothConfirmed')}</InlineMessage> : null}
      {canConfirm && outdated ? <InlineMessage tone="info">{t('exitLines.recalculateFirst')}</InlineMessage> : null}
      {showForm ? (
        <form
          ref={form}
          noValidate
          aria-labelledby={titleId}
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          {owed > 0 ? (
            <Confirm
              name="deduct_notice_owed"
              label={t('exitLines.deduct')}
              hint={t('exitLines.deductHint')}
              error={errors.deduct ? t(errors.deduct) : undefined}
              checked={values.deduct}
              disabled={saving}
              onChange={(deduct) => setValues({ ...values, deduct })}
            />
          ) : null}
          {unlawful ? (
            <Field label={t('exitLines.contract')} hint={t('exitLines.contractHint')} error={errors.contract ? t(errors.contract) : undefined}>
              {(control) => (
                <Input
                  {...control}
                  type="text"
                  inputMode="decimal"
                  dir="ltr"
                  name="contract_compensation"
                  className="max-w-48 text-end"
                  disabled={saving}
                  value={values.contract}
                  onChange={(event) => setValues({ ...values, contract: event.target.value })}
                />
              )}
            </Field>
          ) : null}
          {both ? (
            <Confirm
              name="confirm_notice_and_compensation"
              label={t('exitLines.both')}
              hint={t('exitLines.bothHint')}
              error={errors.both ? t(errors.both) : undefined}
              checked={values.both}
              disabled={saving}
              onChange={(next) => setValues({ ...values, both: next })}
            />
          ) : null}
          {changed ? (
            <InlineMessage tone="warning" role="alert">
              {t('exitLines.amountsChanged')}
            </InlineMessage>
          ) : null}
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <div>
            <Button type="submit" disabled={saving}>
              <SaveIcon aria-hidden="true" />
              {saving ? t('exitLines.saving') : t('exitLines.save')}
            </Button>
          </div>
        </form>
      ) : null}
    </section>
  );
}

function Line({ title, amount, state, children }: { title: string; amount: number; state: string; children: ReactNode }) {
  return (
    <li className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2">
      <div className="min-w-0 flex-1">
        <p className="font-medium">{title}</p>
        <p className="text-muted-foreground">{children}</p>
      </div>
      <div className="text-end">
        <p className="font-semibold">
          <Money halalas={amount} unit />
        </p>
        <p className="text-xs text-muted-foreground">{state}</p>
      </div>
    </li>
  );
}

/** A confirmation with its own hint and error, linked for assistive tech. */
function Confirm({
  name,
  label,
  hint,
  error,
  checked,
  disabled,
  onChange,
}: {
  name: string;
  label: string;
  hint: string;
  error?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1 text-sm">
      <label className="flex min-h-11 items-center gap-2 font-medium">
        <input
          type="checkbox"
          name={name}
          className="size-4 shrink-0 accent-primary"
          aria-describedby={error ? `${id}-hint ${id}-error` : `${id}-hint`}
          aria-invalid={error ? true : undefined}
          checked={checked}
          disabled={disabled}
          onChange={(event) => onChange(event.target.checked)}
        />
        {label}
      </label>
      <p id={`${id}-hint`} className="text-xs text-muted-foreground">
        {hint}
      </p>
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </div>
  );
}
