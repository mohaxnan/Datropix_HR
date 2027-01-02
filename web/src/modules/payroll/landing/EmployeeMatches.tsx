import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { EmployeeMonth, EmployeeMonths } from './monthsContract';
import { textLinkClasses } from './parts';

const DELAY_MS = 300;
const SHORTEST = 2;
/** Each of them costs a question of his own. */
const MOST = 5;

interface Match {
  employee: EmployeeMonths['employee'];
  /** Null: the server names no group for him in the month. Some readers are told nothing of a later month, so it is not said that nobody pays him (q1141-5). */
  month: EmployeeMonth | null;
}
interface Found {
  key: string;
  matches: Match[];
  more: boolean;
}

/** The employees the typed words find, each with the pay group of the month (T-0280). Only for who may read employees. */
export function useEmployeeMatches(typed: string, month: string) {
  const client = useApiClient();
  const may = usePermissions().can(PERMISSION.employeeRead);
  const words = typed.trim();
  const [query, setQuery] = useState('');
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(words), DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [words]);
  const wanted = may && words.length >= SHORTEST;
  const asked = may && query.length >= SHORTEST ? query : '';
  const { state, reload } = useApiLoad<Found>(async () => {
    const key = `${month} ${asked}`;
    if (!asked) return { data: { key, matches: [], more: false }, response: new Response() };
    const people = await peopleApi.listEmployees(client, { q: asked, limit: MOST });
    if (!people.response.ok || !people.data) return { error: people.error, response: people.response };
    const answers = await Promise.all(people.data.items.map(({ id }) => callApi(() => payrollApi.monthsOfEmployee(client, { employee_id: id, from: month, to: month }))));
    const matches: Match[] = [];
    for (const answer of answers) {
      if (answer.ok) matches.push({ employee: answer.data.employee, month: answer.data.items.find((item) => item.month === month) ?? null });
      // To a manager of a pay group somebody his groups do not pay is not there.
      else if (answer.failure.code !== 'NOT_FOUND') throw new Error('The months of an employee could not be read');
    }
    return { data: { key, matches, more: people.data.page.has_more }, response: people.response };
  }, [client, asked, month]);
  const known = state.status === 'ready' && state.data.key === `${month} ${words}` ? state.data : null;
  const failed = wanted && state.status === 'failed' && asked === words;
  return { may, matches: wanted ? (known?.matches ?? []) : [], more: wanted && !!known?.more, loading: wanted && !known && !failed, failed, reload };
}

/** Why he has no payslip in the run of his group. "Yet" only while one can still come (#1141). */
const withoutPayslip = (status: EmployeeMonth['run_status']) => (status === 'LOCKED' ? 'notIn' : status === 'SKIPPED' ? 'skipped' : 'notYet');

/** Under the search: who was found, which group pays him in the month, and his payslip where he has one. */
export function EmployeeMatches({ found, month }: { found: ReturnType<typeof useEmployeeMatches>; month: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  if (found.failed) {
    return (
      <InlineMessage tone="warning" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
        <p className="min-w-0 flex-1 basis-60">{t('landing.matches.failed')}</p>
        <Button type="button" variant="outline" className="max-md:h-11" onClick={found.reload}>
          {t('landing.retry')}
        </Button>
      </InlineMessage>
    );
  }
  if (found.matches.length === 0) return null;
  return (
    <section aria-label={t('landing.matches.title')} className="mb-3.5 rounded-card border border-border bg-card px-4 py-3 text-sm">
      <ul role="status" className="flex flex-col gap-1.5">
        {found.matches.map(({ employee, month: one }) => (
          <li key={employee.id} data-match={employee.id} className="wrap-anywhere">
            <span className="font-semibold">{pick(employee.full_name_ar, employee.full_name_en || employee.full_name_ar)}</span> <Ltr>({employee.employee_code})</Ltr>:{' '}
            {one ? pick(one.name_ar, one.name_en || one.name_ar) : t('landing.matches.nobody', { month: monthLabel(month) })}
            {one?.run_id && one.has_payslip ? (
              <>
                {' · '}
                <Link href={PAYROLL_PATHS.payslip(one.run_id, employee.id)} className={textLinkClasses}>
                  {t(one.is_trial ? 'landing.matches.trialPayslip' : 'landing.matches.payslip')}
                </Link>
                {/* A payslip alone does not say that he is paid (q1133-2). */}
                {one.left_out ? <span className="text-muted-foreground"> · {t('landing.matches.leftOut')}</span> : null}
              </>
            ) : one?.run_id ? (
              <span className="text-muted-foreground"> · {t(`landing.matches.${withoutPayslip(one.run_status)}`)}</span>
            ) : null}
          </li>
        ))}
      </ul>
      {found.more ? <p className="mt-2 text-xs text-muted-foreground">{t('landing.matches.more')}</p> : null}
    </section>
  );
}
