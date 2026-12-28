import { ListChecksIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr, Notice, NotSet, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { dayWords, payPercent } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { LeaveType } from './leaveTypes';
import { audienceKind, groupTypes } from './leaveTypesModel';
import { leaveTdClasses, leaveThClasses, useLawSourceText } from './leaveUi';
import { CompanyTypeDialog, TypeVersionDialog } from './LeaveTypeDialogs';
import { SickPaperQuestion } from './SickPaperQuestion';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * The leave types of the company (T-0248 S3), under «أنواع الإجازات» of `/admin/leave`: the labour law's types and the
 * company's own, each as its version in force today. A change is a new version from a date; nothing is ever deleted.
 */
export function LeaveTypesPanel() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const { state, reload } = useApiLoad(() => leaveApi.listTypes(client), [client]);
  const [editing, setEditing] = useState<LeaveType | null>(null);
  const [adding, setAdding] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);

  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  if (state.data.items.length === 0) {
    return <EmptyState icon={ListChecksIcon} title={t('types.emptyTitle')} description={t('types.empty')} />;
  }
  const { statutory, company } = groupTypes(state.data.items);

  function saved(type: LeaveType) {
    setEditing(null);
    setNotice(t('types.saved', { name: pick(type.name_ar, type.name_en), date: dates.civil(type.effective_from) }));
    // The list shows the version in force today: a future version only appears from its date.
    reload();
  }

  function created(type: LeaveType) {
    setAdding(false);
    setNotice(t('types.create.saved', { name: pick(type.name_ar, type.name_en), date: dates.civil(type.effective_from) }));
    reload();
  }

  return (
    <>
      <Notice text={notice} />
      <SickPaperQuestion
        types={state.data.items}
        onAnswered={(text) => {
          setNotice(text);
          reload();
        }}
      />
      <section aria-labelledby="leave-types-statutory" className="mb-8 flex flex-col gap-3">
        <div>
          <h2 id="leave-types-statutory" className="text-lg font-semibold">
            {t('types.group.statutory')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('types.group.statutoryHelp')}</p>
        </div>
        <TypesTable label={t('types.group.statutory')} types={statutory} canManage={canManage} onEdit={setEditing} />
      </section>
      <section aria-labelledby="leave-types-company" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div>
            <h2 id="leave-types-company" className="text-lg font-semibold">
              {t('types.group.company')}
            </h2>
            <p className="text-sm text-muted-foreground">{t('types.group.companyHelp')}</p>
          </div>
          {canManage ? (
            <Button type="button" onClick={() => setAdding(true)}>
              <PlusIcon aria-hidden="true" />
              {t('types.create.open')}
            </Button>
          ) : null}
        </div>
        {company.length === 0 ? (
          <EmptyState icon={ListChecksIcon} title={t('types.group.companyEmptyTitle')} description={t('types.group.companyEmpty')} />
        ) : (
          <TypesTable label={t('types.group.company')} types={company} canManage={canManage} onEdit={setEditing} company />
        )}
      </section>
      {editing ? <TypeVersionDialog type={editing} onClose={() => setEditing(null)} onSaved={saved} /> : null}
      {adding ? <CompanyTypeDialog onClose={() => setAdding(false)} onSaved={created} /> : null}
    </>
  );
}

function TypesTable({
  label,
  types,
  canManage,
  onEdit,
  company = false,
}: {
  label: string;
  types: readonly LeaveType[];
  canManage: boolean;
  onEdit: (type: LeaveType) => void;
  company?: boolean;
}) {
  const { t } = useLeaveTranslation();
  const pick = usePick();
  const dates = useDateFormatters();

  const lawSourceText = useLawSourceText();
  /** "5 days" with the plural form its number takes (u635-4). */
  const days = (n: number) => t('common.days', { ...dayWords(n) });

  const entitlement = (type: LeaveType) => {
    if (type.balance_rule === 'ACCRUAL') {
      return type.annual_days_after && type.threshold_years
        ? t('types.accrualAfter', { days: days(type.annual_days ?? 0), after: days(type.annual_days_after), years: type.threshold_years })
        : t('types.accrual', { days: days(type.annual_days ?? 0) });
    }
    if (type.balance_rule === 'SICK_TIERS') {
      return (type.pay_tiers ?? []).map((tier) => t('types.tier', { days: days(tier.days), pay: payPercent(tier.pay_bp) })).join(' · ');
    }
    return t('types.noBalance');
  };

  return (
    <TableRegion label={label}>
      <table className="w-full text-sm">
        <caption className="sr-only">{label}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={leaveThClasses}>{t('types.col.name')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.entitlement')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.counting')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.pay')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.limits')}</th>
            <th scope="col" className={leaveThClasses}>{company ? t('types.col.audience') : t('types.col.law')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.state')}</th>
            <th scope="col" className={leaveThClasses}>{t('types.col.since')}</th>
            {canManage ? <th scope="col" className={leaveThClasses}>{t('types.col.actions')}</th> : null}
          </tr>
        </thead>
        <tbody>
          {types.map((type) => {
            const limits = [
              type.min_days ? t('types.min', { days: days(type.min_days) }) : null,
              type.max_days ? t('types.max', { days: days(type.max_days) }) : null,
              type.max_days_per_year ? t('types.maxPerYear', { days: days(type.max_days_per_year) }) : null,
              type.once_per_employment ? t('types.once') : null,
              type.min_service_days ? t('types.service', { days: days(type.min_service_days) }) : null,
              type.gender ? t(`types.gender.${type.gender}`) : null,
              typeof type.paper_after_days !== 'number' ? null : type.paper_after_days === 0 ? t('types.paperAlways') : t('types.paperAfter', { days: days(type.paper_after_days) }),
              type.event_rule === 'REQUIRED' ? t('types.eventRequired') : type.event_rule === 'OPTIONAL' ? t('types.eventOptional') : null,
              type.self_service === false ? t('types.hrOnly') : null,
              type.private ? t('types.privateShort') : null,
              type.half_day_allowed ? t('types.halfDay.short') : null,
            ].filter(Boolean);
            const name = pick(type.name_ar, type.name_en);
            return (
              <tr key={type.id} className="border-t border-border">
                <th scope="row" className={leaveThClasses}>
                  {name}
                  <span className="block text-xs font-normal text-muted-foreground">
                    <Ltr>{type.code}</Ltr>
                  </span>
                </th>
                <td className={leaveTdClasses}>{entitlement(type)}</td>
                <td className={leaveTdClasses}>{t(`dayCount.${type.day_count}`)}</td>
                <td className={leaveTdClasses}>
                  {type.balance_rule === 'SICK_TIERS' ? t('types.byTier') : t('types.pay', { pay: payPercent(type.pay_bp) })}
                </td>
                <td className={leaveTdClasses}>{limits.length ? limits.join(' · ') : <NotSet />}</td>
                <td className={leaveTdClasses}>
                  {company ? t(`types.audience.${audienceKind(type.audience, type.audience_hidden ?? false)}`) : type.law_ref ? lawSourceText(type.law_ref) : <NotSet />}
                </td>
                <td className={leaveTdClasses}>{type.enabled ? t('types.on') : t('types.off')}</td>
                <td className={leaveTdClasses}>{dates.civil(type.effective_from)}</td>
                {canManage ? (
                  <td className={leaveTdClasses}>
                    <Button type="button" size="sm" variant="outline" aria-label={t('types.newVersionRow', { name })} onClick={() => onEdit(type)}>
                      {t('types.newVersion')}
                    </Button>
                  </td>
                ) : null}
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}
