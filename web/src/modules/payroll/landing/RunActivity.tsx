import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { RunDrawer } from '../run/RunDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { ActivityItem } from './monthsContract';
import { actOf, byDay } from './runActivityModel';

/** What was done with a run, by whom and when (T-0280): the newest first, under its day. Changes of amounts have their own history. */
export function RunActivity({ run, onClose }: { run: PayrollRun; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const { state, reload } = useApiLoad(() => payrollApi.runActivity(client, run.id), [client, run.id]);
  return (
    <RunDrawer title={t('runLog.title')} description={t('runLog.about', { month: monthLabel(run.month) })} onClose={onClose}>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : state.data.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('runLog.none')}</p>
      ) : (
        byDay(state.data.items).map(({ day, items }) => (
          <section key={day} aria-labelledby={`log-${day}`}>
            <h3 id={`log-${day}`} className="mb-2 text-sm font-semibold">{dates.civil(day)}</h3>
            <ol className="flex flex-col divide-y divide-border rounded-card border border-border">
              {items.map((item, index) => (
                <Act key={`${item.at} ${item.action} ${index}`} item={item} />
              ))}
            </ol>
          </section>
        ))
      )}
    </RunDrawer>
  );
}

function Act({ item }: { item: ActivityItem }) {
  const { t } = usePayrollTranslation();
  const { i18n } = useTranslation();
  const pick = usePick();
  const { by, people_count: people, net_total: net } = item;
  const time = new Intl.DateTimeFormat(currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB', { hour: '2-digit', minute: '2-digit', timeZone: 'Asia/Riyadh' }).format(new Date(item.at));
  return (
    <li data-act={item.action} className="flex flex-col gap-0.5 px-3.5 py-3 text-sm">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <p className="font-semibold">{t(`runLog.act.${actOf(item)}`, { defaultValue: t('runLog.act.other'), step: item.step ?? '' })}</p>
        <time dateTime={item.at} className="text-xs text-muted-foreground tabular-nums">{time}</time>
      </div>
      <p className="text-muted-foreground wrap-anywhere">{by ? pick(by.full_name_ar, by.full_name_en || by.full_name_ar) : t(`runLog.by.${item.actor_kind}`)}</p>
      {people !== null || net !== null ? (
        <p className="text-muted-foreground">
          {people !== null ? t('runLog.people', { count: people }) : null}
          {people !== null && net !== null ? t('common.comma') : null}
          {net !== null ? (
            <>
              {t('landing.net')}: <Sar halalas={net} unit />
            </>
          ) : null}
        </p>
      ) : null}
      {item.reason ? (
        <p className="wrap-anywhere">
          <bdi>{item.reason}</bdi>
        </p>
      ) : item.reason_withheld ? (
        <p className="text-xs text-muted-foreground">{t('runLog.withheld')}</p>
      ) : null}
    </li>
  );
}
