import { CalculatorIcon, PlusIcon, ScaleIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { type Errors } from './leaveModel';
import { leaveApi } from './leaveApi';
import {
  type EntitlementField,
  type EntitlementValues,
  LAW_DAYS,
  LAW_DAYS_AFTER,
  LAW_AFTER_YEARS,
  MAX_DAYS,
  emptyEntitlement,
  entitlementServerErrors,
  entitlementValuesOf,
  lawRaisesAtFive,
  toEntitlementInput,
  upgradeAudienceKind,
  validateEntitlement,
} from './leaveEntitlementsModel';
import type { LeaveEntitlement } from './leaveTypes';
import { toLeaveAudience } from './leaveTypesModel';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { LeaveAudienceFields } from './LeaveAudienceFields';
import { Flag } from './LeaveTypeDialogs';
import { RecalculationDialog } from './EntitlementRecalculation';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * «استحقاق الإجازة السنوية» of `/admin/leave` (T-0252 S1): the company's list of annual entitlements (21, 26, 30 days…)
 * with one default, each with an optional upgrade by service for every holder or for some. A change here reaches
 * nobody's balance by itself: an employee gets it when it is assigned on his file or by «إعادة الاحتساب» (preview first).
 */
export function LeaveEntitlementsPanel() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const { state, reload } = useApiLoad(() => leaveApi.listEntitlements(client), [client]);
  const [editing, setEditing] = useState<LeaveEntitlement | 'new' | null>(null);
  const [recalculating, setRecalculating] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);

  if (state.status === 'loading') return <LoadingState lines={5} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const items = state.data.items;
  const hasDefault = items.some((item) => item.is_default && item.active);

  return (
    <section aria-labelledby="leave-entitlements" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="max-w-prose">
          <h2 id="leave-entitlements" className="text-lg font-semibold">
            {t('ent.title')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('ent.help', { days: LAW_DAYS, after: LAW_DAYS_AFTER, years: LAW_AFTER_YEARS })}</p>
        </div>
        {canManage ? (
          <div className="flex flex-wrap gap-2">
            {items.length > 0 ? (
              <Button type="button" variant="outline" onClick={() => setRecalculating(true)}>
                <CalculatorIcon aria-hidden="true" />
                {t('ent.recalc.open')}
              </Button>
            ) : null}
            <Button type="button" onClick={() => setEditing('new')}>
              <PlusIcon aria-hidden="true" />
              {t('ent.add')}
            </Button>
          </div>
        ) : null}
      </div>
      <Notice text={notice} />
      {items.length > 0 && !hasDefault ? <InlineMessage tone="warning">{t('ent.noDefault')}</InlineMessage> : null}
      {items.length === 0 ? (
        <EmptyState icon={ScaleIcon} title={t('ent.emptyTitle')} description={t('ent.empty', { days: LAW_DAYS })} />
      ) : (
        <TableRegion label={t('ent.title')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('ent.title')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={leaveThClasses}>{t('ent.col.name')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.col.days')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.col.upgrade')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.col.holders')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.col.state')}</th>
                {canManage ? <th scope="col" className={leaveThClasses}>{t('types.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {items.map((item) => {
                const name = pick(item.name_ar, item.name_en);
                return (
                  <tr key={item.id} className="border-t border-border">
                    <th scope="row" className={leaveThClasses}>
                      {name}
                      {item.is_default ? (
                        <span className="ms-2 inline-flex rounded-badge border border-info-border bg-info-bg px-2 text-xs font-medium text-info-fg">
                          {t('ent.default')}
                        </span>
                      ) : null}
                    </th>
                    <td className={leaveTdClasses}>{t('ent.daysYear', { n: item.days_per_year })}</td>
                    <td className={leaveTdClasses}>
                      {item.upgrade
                        ? t(`ent.upgradeLine.${upgradeAudienceKind(item)}`, { days: item.upgrade.days_per_year, years: item.upgrade.after_years })
                        : t('ent.noUpgrade')}
                    </td>
                    <td className={leaveTdClasses}>{t('ent.holders', { count: item.holder_count })}</td>
                    <td className={leaveTdClasses}>{item.active ? t('ent.active') : t('ent.inactive')}</td>
                    {canManage ? (
                      <td className={leaveTdClasses}>
                        <Button type="button" size="sm" variant="outline" aria-label={t('ent.editRow', { name })} onClick={() => setEditing(item)}>
                          {t('ent.edit')}
                        </Button>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {editing ? (
        <EntitlementDialog
          entitlement={editing === 'new' ? null : editing}
          first={items.length === 0}
          onClose={() => setEditing(null)}
          onSaved={(saved, isNew) => {
            setEditing(null);
            setNotice(t(isNew ? 'ent.added' : 'ent.saved', { name: pick(saved.name_ar, saved.name_en) }));
            reload();
          }}
        />
      ) : null}
      {recalculating ? (
        <RecalculationDialog
          onClose={() => setRecalculating(false)}
          onWritten={(text) => {
            setRecalculating(false);
            setNotice(text);
            reload();
          }}
        />
      ) : null}
    </section>
  );
}

/** Add or change an entitlement. Below the law (21, or 30 for an upgrade from five years on) is refused as typed. */
function EntitlementDialog({
  entitlement,
  first,
  onClose,
  onSaved,
}: {
  entitlement: LeaveEntitlement | null;
  first: boolean;
  onClose: () => void;
  onSaved: (saved: LeaveEntitlement, isNew: boolean) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [values, setValues] = useState<EntitlementValues>(() => (entitlement ? entitlementValuesOf(entitlement) : emptyEntitlement(first)));
  const [errors, setErrors] = useState<Errors<EntitlementField>>({});
  const [monthsError, setMonthsError] = useState<string | undefined>();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  // The law's floor is said as soon as a number below it is typed, not only on save.
  const live = validateEntitlement(values);
  const lawLive: Errors<EntitlementField> = {
    ...(live.days_per_year === 'leave:ent.law.days' ? { days_per_year: live.days_per_year } : {}),
    ...(live.upgrade_days === 'leave:ent.law.upgrade' ? { upgrade_days: live.upgrade_days } : {}),
  };
  // A field cleared as it is typed holds `undefined` in `errors`: the law's sentence must still show there.
  const shown = (field: EntitlementField) => errors[field] ?? lawLive[field];

  function set<K extends keyof EntitlementValues>(field: K, value: EntitlementValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    setErrors((prev) => ({ ...prev, [field]: undefined, ...(field === 'has_upgrade' ? { after_years: undefined, upgrade_days: undefined } : {}) }));
  }

  async function submit(): Promise<boolean> {
    const found = validateEntitlement(values);
    const audience = values.has_upgrade ? toLeaveAudience(values.audience) : null;
    setErrors(found);
    setFailure(null);
    setMonthsError(audience === undefined ? t('types.audienceMonths') : undefined);
    if (Object.keys(found).length > 0 || audience === undefined) return true;
    setSaving(true);
    const body = toEntitlementInput(values, audience);
    const outcome = await callApi(() => (entitlement ? leaveApi.updateEntitlement(client, entitlement.id, body) : leaveApi.createEntitlement(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, !entitlement);
      return false;
    }
    const server = entitlementServerErrors(outcome.failure.details);
    setErrors(server);
    setFailure(outcome.failure);
    return Object.keys(server).filter((field) => field !== 'audience').length > 0;
  }

  const error = (field: EntitlementField) => (shown(field) ? t(shown(field)!, { days: LAW_DAYS, after: LAW_DAYS_AFTER, years: LAW_AFTER_YEARS, max: MAX_DAYS }) : undefined);
  const number = (field: 'days_per_year' | 'after_years' | 'upgrade_days', label: string, hint: string, min: number) => (
    <Field label={label} required hint={hint} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type="number"
          dir="ltr"
          inputMode="numeric"
          min={min}
          max={field === 'after_years' ? 50 : MAX_DAYS}
          value={values[field]}
          onChange={(event) => set(field, event.target.value)}
        />
      )}
    </Field>
  );
  const upgradeMin = Number(values.after_years) >= LAW_AFTER_YEARS ? LAW_DAYS_AFTER : Math.max(LAW_DAYS, Number(values.days_per_year) + 1 || LAW_DAYS);

  return (
    <FormDialog
      title={entitlement ? t('ent.dialog.editTitle', { name: pick(entitlement.name_ar, entitlement.name_en) }) : t('ent.dialog.addTitle')}
      description={t('ent.dialog.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean) || !!monthsError}
      onClose={onClose}
      onSubmit={submit}
      wide
      stickyActions
    >
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('ent.field.name_ar')} required error={error('name_ar')}>
          {(control) => <Input {...control} name="name_ar" autoComplete="off" value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />}
        </Field>
        <Field label={t('ent.field.name_en')} required error={error('name_en')}>
          {(control) => <Input {...control} name="name_en" dir="ltr" autoComplete="off" value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />}
        </Field>
        {number('days_per_year', t('ent.field.days_per_year'), t('ent.hint.days', { days: LAW_DAYS }), LAW_DAYS)}
      </div>
      {lawRaisesAtFive(values) ? <p className="text-xs text-muted-foreground">{t('ent.hint.lawAtFive', { after: LAW_DAYS_AFTER, years: LAW_AFTER_YEARS })}</p> : null}
      <Flag
        name="has_upgrade"
        label={t('ent.field.has_upgrade')}
        hint={t('ent.hint.upgrade')}
        checked={values.has_upgrade}
        onChange={(on) => set('has_upgrade', on)}
      />
      {values.has_upgrade ? (
        <>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            {number('after_years', t('ent.field.after_years'), t('ent.hint.after'), 1)}
            {number('upgrade_days', t('ent.field.upgrade_days'), t('ent.hint.upgradeDays', { after: LAW_DAYS_AFTER, years: LAW_AFTER_YEARS }), upgradeMin)}
          </div>
          <LeaveAudienceFields
            value={values.audience}
            onChange={(next) => {
              set('audience', next);
              setMonthsError(undefined);
            }}
            monthsError={monthsError}
            failure={failure}
            legend={t('ent.field.audience')}
            allLabel={t('ent.audienceAll')}
            fieldPrefix="upgrade.audience"
            name="upgrade_audience_mode"
          />
        </>
      ) : null}
      <Flag
        name="is_default"
        label={t('ent.field.is_default')}
        hint={t('ent.hint.default')}
        checked={values.is_default}
        onChange={(on) => set('is_default', on)}
        error={error('is_default')}
      />
      <Flag
        name="active"
        label={t('ent.field.active')}
        hint={t('ent.hint.active')}
        checked={values.active}
        onChange={(on) => set('active', on)}
      />
      {entitlement ? <InlineMessage tone="info">{t('ent.dialog.noRewrite')}</InlineMessage> : null}
    </FormDialog>
  );
}
