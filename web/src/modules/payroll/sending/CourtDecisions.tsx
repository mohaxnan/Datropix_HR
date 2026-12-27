import { GavelIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { payrollApi } from '../payrollApi';
import type { CourtDecision } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type CourtErrors, type CourtValues, courtServerErrors, validateCourt } from './sendingModel';

/** Records what a judgment says, as it is written. Nothing is taken from anybody by it. */
export function CourtDecisionDialog({ employeeId, name, onClose, onSaved }: { employeeId: string; name: string; onClose: () => void; onSaved: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<CourtValues>({ reference: '', decided_on: '', unit: 'AMOUNT', amount: '', share: '' });
  const [errors, setErrors] = useState<CourtErrors>({});
  const [whole, setWhole] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = (part: Partial<CourtValues>) => setValues((prev) => ({ ...prev, ...part }));
  const err = (key: keyof CourtValues) => (errors[key] ? t(errors[key]!) : undefined);

  async function submit() {
    const checked = validateCourt(values, today);
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    setWhole(null);
    const outcome = await callApi(() => payrollApi.addCourtDecision(client, employeeId, body));
    setSaving(false);
    if (outcome.ok) {
      onSaved();
      return false;
    }
    const refused = courtServerErrors(outcome.failure.details);
    setErrors(refused.errors);
    setWhole(refused.whole);
    const named = Object.keys(refused.errors).length > 0;
    if (!named && !refused.whole) setFailure(outcome.failure);
    return named;
  }

  return (
    <FormDialog
      title={t('court.title', { name })}
      description={t('court.lead')}
      saving={saving}
      failure={failure}
      denied={t('amountsRight.deniedBoth')}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('court.save')}
    >
      {whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(whole)}
        </InlineMessage>
      ) : null}
      <Field label={t('court.reference')} hint={t('court.referenceHint')} required error={err('reference')}>
        {(control) => <Input {...control} value={values.reference} onChange={({ target }) => set({ reference: target.value })} />}
      </Field>
      <Field label={t('court.decidedOn')} required error={err('decided_on')}>
        {(control) => <Input {...control} type="date" max={today} value={values.decided_on} onChange={({ target }) => set({ decided_on: target.value })} />}
      </Field>
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('court.most')}</legend>
        {(['AMOUNT', 'SHARE'] as const).map((unit) => (
          <label key={unit} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="court-unit" className="size-4 accent-primary" checked={values.unit === unit} onChange={() => set({ unit })} />
            {t(`court.unit.${unit}`)}
          </label>
        ))}
      </fieldset>
      {values.unit === 'AMOUNT' ? (
        <Field label={t('court.amount')} hint={t('court.amountHint')} required error={err('amount')}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.amount} onChange={({ target }) => set({ amount: target.value })} />}
        </Field>
      ) : (
        <Field label={t('court.share')} hint={t('court.shareHint')} required error={err('share')}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.share} onChange={({ target }) => set({ share: target.value })} />}
        </Field>
      )}
      <InlineMessage tone="info">
        <ul className="flex list-disc flex-col gap-1 ps-5">
          <li>{t('court.effect.limit')}</li>
          <li>{t('court.effect.stays')}</li>
          <li>{t('court.effect.fixed')}</li>
        </ul>
      </InlineMessage>
    </FormDialog>
  );
}

function EndDialog({ decision, onClose, onEnded }: { decision: CourtDecision; onClose: () => void; onEnded: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const own = failure ? courtServerErrors(failure.details).whole : null;
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.endCourtDecision(client, decision.id));
    setSaving(false);
    if (outcome.ok) onEnded();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('court.end.title')}
      description={t('court.end.text')}
      saving={saving}
      failure={own ? null : failure}
      denied={t('amountsRight.deniedBoth')}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('court.end.save')}
      submitVariant="destructive"
      hideSubmit={own !== null}
    >
      {own ? (
        <InlineMessage tone="danger" role="alert">
          {t(own)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

/** In the employee's pay tab: the decisions that allow more than half of his wage to be deducted, the ended ones too. */
export function CourtDecisionsSection({ employeeId, name }: { employeeId: string; name: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const heading = useId();
  const permissions = usePermissions();
  // Recording or ending one changes what is deducted: both rights (T-0244 S3, s775-1).
  const [manages, amounts] = [permissions.can(PERMISSION.payrollRunManage), permissions.can(PERMISSION.payrollRunEditAmounts)];
  const mayManage = manages && amounts;
  const { state, reload } = useApiLoad(() => payrollApi.courtDecisions(client, employeeId), [client, employeeId]);
  const [adding, setAdding] = useState(false);
  const [ending, setEnding] = useState<CourtDecision | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const items = state.status === 'ready' ? state.data.items : [];
  const inForce = items.some((item) => item.ended_at === null);

  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id={heading} className="text-base font-semibold">
          {t('court.section')}
        </h2>
        {mayManage && state.status === 'ready' && !inForce ? (
          <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setAdding(true)}>
            <GavelIcon aria-hidden="true" />
            {t('court.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      <p className="text-sm text-muted-foreground">{t('court.sectionHint')}</p>
      {manages !== amounts ? <p className="text-sm text-muted-foreground">{t('amountsRight.noRightBoth')}</p> : null}
      {state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && items.length === 0 ? <p className="text-sm">{t('court.none')}</p> : null}
      {items.length > 0 ? (
        <ul className="divide-y divide-border rounded-card border border-border bg-card">
          {items.map((item) => (
            <li key={item.id} className="flex flex-wrap items-start justify-between gap-3 p-4 text-sm">
              <div className="min-w-0">
                <p className="font-semibold wrap-anywhere">{t('court.number', { reference: item.reference })}</p>
                <p>
                  {item.month_amount === null ? (
                    t('court.upToShare', { share: (item.share_bp ?? 0) / 100 })
                  ) : (
                    <>
                      {t('court.upTo')} <Sar halalas={item.month_amount} unit />
                    </>
                  )}
                </p>
                <p className="text-muted-foreground">
                  {t('court.dated', { date: dates.civil(item.decided_on) })} ·{' '}
                  {t(item.created_by ? 'court.recordedBy' : 'court.recorded', {
                    name: item.created_by ? pick(item.created_by.full_name_ar, item.created_by.full_name_en) : '',
                    date: dates.instant(item.created_at),
                  })}
                </p>
                <p className={item.ended_at ? 'text-muted-foreground' : 'font-medium'}>{item.ended_at ? t('court.ended', { date: dates.instant(item.ended_at) }) : t('court.inForce')}</p>
              </div>
              {mayManage && !item.ended_at ? (
                <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setEnding(item)}>
                  {t('court.end.open')}
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {adding ? (
        <CourtDecisionDialog
          employeeId={employeeId}
          name={name}
          onClose={() => setAdding(false)}
          onSaved={() => {
            setAdding(false);
            setNotice(t('court.saved'));
            reload();
          }}
        />
      ) : null}
      {ending ? (
        <EndDialog
          decision={ending}
          onClose={() => setEnding(null)}
          onEnded={() => {
            setEnding(null);
            setNotice(t('court.end.done'));
            reload();
          }}
        />
      ) : null}
    </section>
  );
}
