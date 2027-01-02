import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { calcSettingsApi } from './calcSettingsApi';
import { type DayRules, type Setting, differsFrom, hasWords, takesSetting, valueOf } from './calcSettingsModel';

/** A value in words: its short name and what it means. A value this screen has no words for is never printed as a code. */
export function useValueText() {
  const { t } = usePayrollTranslation();
  return {
    label: (setting: Setting, value: string): string => (hasWords(setting, value) ? t(`calc.${setting}.value.${value}`) : t('calc.otherValue')),
    about: (setting: Setting, value: string): string => (hasWords(setting, value) ? t(`calc.${setting}.valueAbout.${value}`) : t('calc.otherValueAbout')),
  };
}

/**
 * On the page of a run, only when it matters: the run was opened with other values than its pay group's settings
 * say now, and keeps its own (T-0251 S1). While both agree the settings page tells the reader everything, and the
 * run page stays as it is. A failed read shows nothing: the note is help, not a part of the run.
 */
export function RunDayRulesNote({ run }: { run: Pick<PayrollRun, 'id' | 'day_rules' | 'pay_group_id' | 'status' | 'reviewed_at' | 'approval_request_id'> }) {
  const rules = run.day_rules;
  if (!rules || !run.pay_group_id) return null;
  // Only a run that was never sent can be deleted and opened again with the values of today.
  const canReopen = (run.status === 'DRAFT' || run.status === 'CALCULATED') && run.reviewed_at === null && run.approval_request_id === null;
  return <DifferentRules runId={run.id} rules={rules} payGroupId={run.pay_group_id} canReopen={canReopen} />;
}

function DifferentRules({ runId, rules, payGroupId, canReopen }: { runId: string; rules: DayRules; payGroupId: string; canReopen: boolean }) {
  const { t } = usePayrollTranslation();
  const text = useValueText();
  const client = useApiClient();
  const { state } = useApiLoad(() => calcSettingsApi.read(client, payGroupId), [client, payGroupId]);
  if (state.status !== 'ready') return null;
  const settings = state.data;
  const changed = differsFrom(rules, settings);
  if (changed.length === 0) return null;
  /** Those an open run that was never locked takes when it is calculated again (T-0286). */
  const taken = changed.filter((setting) => takesSetting(settings, runId, setting));
  const follows = taken.length;
  return (
    <section aria-labelledby="run-day-rules" className="mb-4 rounded-input border border-info-border bg-info-bg px-4 py-3 text-sm text-info-fg">
      <h2 id="run-day-rules" className="font-semibold">
        {t('calc.run.title')}
      </h2>
      <ul className="mt-1 list-disc ps-5">
        {changed.map((setting) => (
          <li key={setting}>
            {t('calc.run.line', {
              setting: t(`calc.${setting}.title`),
              own: text.label(setting, valueOf(rules, setting)),
              now: text.label(setting, valueOf(settings, setting)),
            })}
          </li>
        ))}
      </ul>
      <p className="mt-1">
        {follows ? t('calc.run.whyFollows', { settings: taken.map((setting) => t(`calc.${setting}.title`)).join(t('common.comma')) }) : null} {follows === changed.length ? null : t(canReopen ? 'calc.run.whyOpen' : follows ? 'calc.run.whyKeptOthers' : 'calc.run.whyKept')}{' '}
        <Link href={PAYROLL_PATHS.payGroup(payGroupId)} className="underline underline-offset-4">
          {t('calc.run.open')}
        </Link>
      </p>
    </section>
  );
}
