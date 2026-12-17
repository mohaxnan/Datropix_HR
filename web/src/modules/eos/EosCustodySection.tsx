import { SaveIcon } from 'lucide-react';
import { type RefObject, useId, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PaperButton } from '@/modules/custody/custodyUi';
import { DamageAtExit } from '@/modules/custody/damageUi';
import { useCustodyTranslation } from '@/modules/custody/useCustodyTranslation';
import { eosApi } from './eosApi';
import { type CustodyErrors, type CustodyFormValues, WAIVER_MAX, WAIVER_MIN, custodyFormOf, custodyServerErrors, uncharged, validateCustody } from './eosModel';
import type { CustodyItem, Settlement } from './eosTypes';
import { Money, moneyClasses, tdClasses, thClasses } from './eosUi';
import { useEosTranslation } from './useEosTranslation';

export const CUSTODY_SECTION_ID = 'eos-custody';

/**
 * Un-returned custody on the settlement (T-0125). While DRAFT, HR types a charge per item (deducted
 * from the settlement) or leaves it empty and writes one waiver reason (10–1000 characters, audited
 * by the server) for what is left; saving recalculates the settlement. Otherwise read-only. Not
 * printed: the printed settlement carries the deduction line instead (EosBreakdown).
 */
export function EosCustodySection({
  settlement,
  editable,
  headingRef,
  onSaved,
}: {
  settlement: Settlement;
  editable: boolean;
  headingRef: RefObject<HTMLHeadingElement | null>;
  onSaved: (settlement: Settlement) => void;
}) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const items = settlement.custody;
  const [values, setValues] = useState<CustodyFormValues>(() => custodyFormOf(settlement));
  const [errors, setErrors] = useState<CustodyErrors>({ amounts: {} });
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const left = uncharged(items, values);
  const waived = settlement.warnings.includes('CUSTODY_WAIVED');
  const outstanding = settlement.warnings.includes('CUSTODY_OUTSTANDING');
  const change = setValues;

  /** Saving recalculates the settlement; the page re-keys this section with the new one. */
  async function save() {
    const { errors: next, body } = validateCustody(items, values);
    setErrors(next);
    if (!body) return;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => eosApi.resolveCustody(client, settlement.id, body));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return;
    }
    const fields = custodyServerErrors(outcome.failure.details, body);
    if (fields) setErrors(fields);
    else setFailure(outcome.failure);
  }

  return (
    <section id={CUSTODY_SECTION_ID} aria-labelledby={`${CUSTODY_SECTION_ID}-title`} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 print:hidden">
      <h2 id={`${CUSTODY_SECTION_ID}-title`} ref={headingRef} tabIndex={-1} className="text-base font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('custody.title')}
      </h2>
      {items.length === 0 ? (
        <InlineMessage tone="success">{t('custody.none')}</InlineMessage>
      ) : (
        <>
          <p className="text-sm text-muted-foreground">{editable ? t('custody.hint') : t('custody.readOnlyHint')}</p>
          <CustodyTable items={items} values={values} errors={errors} editable={editable} onChange={(id, amount) => change({ ...values, amounts: { ...values.amounts, [id]: amount } })} />
          {editable && left.length > 0 ? (
            <Field
              label={t('custody.reason', { n: left.length })}
              hint={t('custody.reasonHint', { min: WAIVER_MIN, max: WAIVER_MAX })}
              required
              error={errors.reason ? t(errors.reason, { min: WAIVER_MIN, max: WAIVER_MAX }) : undefined}
            >
              {(control) => (
                <textarea
                  {...control}
                  name="override_reason"
                  rows={3}
                  maxLength={WAIVER_MAX}
                  className="min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
                  value={values.reason}
                  onChange={(event) => change({ ...values, reason: event.target.value })}
                />
              )}
            </Field>
          ) : null}
          {!editable && settlement.custody_override_reason ? (
            <p className="text-sm">
              <span className="text-muted-foreground">{t('custody.savedReason')}: </span>
              {settlement.custody_override_reason}
            </p>
          ) : null}
          {outstanding ? <InlineMessage tone="warning">{t('custody.blocking')}</InlineMessage> : null}
          {waived && !outstanding ? <InlineMessage tone="info">{t('custody.waived')}</InlineMessage> : null}
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          {editable ? (
            <div>
              <Button type="button" disabled={saving} onClick={() => void save()}>
                <SaveIcon aria-hidden="true" />
                {saving ? t('custody.saving') : t('custody.save')}
              </Button>
            </div>
          ) : null}
          {editable ? <p className="text-sm text-muted-foreground">{t('custody.closes')}</p> : null}
        </>
      )}
      <DamageAtExit employeeId={settlement.employee_id} />
      {/* Nothing is with him any more, or the confirmed settlement closed what was. */}
      {(items.length === 0 || settlement.status === 'CONFIRMED') && can(PERMISSION.custodyAssignmentRead) ? (
        <PaperButton paper={{ kind: 'CLEARANCE', employeeId: settlement.employee_id }} />
      ) : null}
    </section>
  );
}

function CustodyTable({
  items,
  values,
  errors,
  editable,
  onChange,
}: {
  items: CustodyItem[];
  values: CustodyFormValues;
  errors: CustodyErrors;
  editable: boolean;
  onChange: (assignmentId: string, amount: string) => void;
}) {
  const { t } = useEosTranslation();
  const custody = useCustodyTranslation();
  const dates = useDateFormatters();
  const base = useId();
  const chargeHeader = `${base}-charge`;
  return (
    <div className="relative overflow-x-auto">
      <table className="w-full text-sm">
        <caption className="sr-only">{t('custody.caption')}</caption>
        <thead className="border-b border-border text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('custody.col.item')}</th>
            <th scope="col" className={thClasses}>{t('custody.col.assignedOn')}</th>
            <th scope="col" className={moneyClasses}>{t('custody.col.bookValue')}</th>
            <th scope="col" id={chargeHeader} className={thClasses}>{t('custody.col.charge')}</th>
          </tr>
        </thead>
        <tbody>
          {items.map((item) => {
            const rowId = `${base}-${item.assignment_id}`;
            const errorId = `${rowId}-error`;
            const hintId = `${rowId}-hint`;
            const error = errors.amounts[item.assignment_id];
            const typed = (values.amounts[item.assignment_id] ?? '').trim();
            return (
              <tr key={item.assignment_id} className="border-b border-border">
                <th scope="row" id={rowId} className={`${thClasses} font-normal`}>
                  {custody.t(`category.${item.category}`, { defaultValue: item.category })}{' '}
                  <bdi dir="ltr" className="font-mono">{item.asset_code}</bdi>
                </th>
                <td className={tdClasses}>{dates.civil(item.assigned_on)}</td>
                <td className={moneyClasses}>{item.book_value > 0 ? <Money halalas={item.book_value} /> : t('custody.noValue')}</td>
                <td className={tdClasses}>
                  {editable ? (
                    <div className="flex flex-col gap-1">
                      <Input
                        type="text"
                        inputMode="decimal"
                        dir="ltr"
                        name={`charge-${item.assignment_id}`}
                        className="w-36 text-end"
                        aria-labelledby={`${chargeHeader} ${rowId}`}
                        aria-invalid={error ? true : undefined}
                        aria-describedby={error ? errorId : !typed ? hintId : undefined}
                        value={values.amounts[item.assignment_id] ?? ''}
                        onChange={(event) => onChange(item.assignment_id, event.target.value)}
                      />
                      {error ? (
                        <span id={errorId} className="text-xs font-medium text-danger-fg">
                          {t(error)}
                        </span>
                      ) : !typed ? (
                        <span id={hintId} className="text-xs text-muted-foreground">{t('custody.toWaive')}</span>
                      ) : null}
                    </div>
                  ) : item.charge !== null ? (
                    <Money halalas={item.charge} unit />
                  ) : (
                    <span className="text-muted-foreground">{t('custody.notCharged')}</span>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
