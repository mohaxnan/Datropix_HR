import { InfoIcon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useId } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { holdsApi } from './holdsApi';
import { type ExcludedPerson, type ExclusionReason, exclusionFixOf, exclusionsProblemOf } from './holdsModel';

/**
 * The people the calculated run does not pay (T-0244 S7), grouped by the reason the calculation stored, each with
 * the place to put it right. Read again with every calculation (`calculated_at` is in the key of the caller); nothing
 * at all for a reader without the right, and nothing when nobody is left out.
 */
export function RunExclusions({ run, outdated }: { run: Pick<PayrollRun, 'id'>; /** Changed after the calculation. */ outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const heading = useId();
  const loaded = useApiLoad(() => holdsApi.exclusions(client, run.id), [client, run.id]);
  const problem = loaded.state.status === 'failed' ? exclusionsProblemOf(loaded.state.failure) : null;
  // 403: not his to read. 404 / not calculated: the run page itself says so.
  if (problem === 'hidden' || problem === 'notFound' || problem === 'notCalculated') return null;
  if (loaded.state.status === 'ready' && loaded.state.data.total === 0) return null;

  let body: ReactNode;
  if (loaded.state.status === 'loading') body = <LoadingState lines={2} label={t('exclusions.loading')} />;
  else if (loaded.state.status === 'failed') {
    body = (
      <div role="alert" className="flex flex-wrap items-center gap-3">
        <InlineMessage tone="danger">{t('exclusions.failed')}</InlineMessage>
        <Button type="button" variant="outline" size="sm" onClick={loaded.reload}>
          {t('exclusions.retry')}
        </Button>
      </div>
    );
  } else {
    const data = loaded.state.data;
    body = (
      <div className="flex flex-col gap-4">
        {outdated ? (
          <InlineMessage tone="warning" role="status">
            {t('exclusions.outdated')}
          </InlineMessage>
        ) : null}
        {data.groups.map((group) => (
          <ReasonGroup key={group.reason} reason={group.reason} count={group.count} people={group.people} runId={run.id} />
        ))}
      </div>
    );
  }

  const total = loaded.state.status === 'ready' ? loaded.state.data.total : null;
  return (
    <section aria-labelledby={heading} className="mb-6 rounded-card border border-warning-border bg-card p-4" data-run-exclusions="">
      <h2 id={heading} className="mb-1 text-base font-semibold">
        {total === null ? t('exclusions.titleBare') : t('exclusions.title', { count: total })}
      </h2>
      <p className="mb-3 text-sm text-muted-foreground">{t('exclusions.lead')}</p>
      {body}
    </section>
  );
}

function ReasonGroup({ reason, count, people, runId }: { reason: ExclusionReason; count: number; people: readonly ExcludedPerson[]; runId: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const permissions = usePermissions();
  const heading = useId();
  return (
    <section aria-labelledby={heading} data-exclusion-reason={reason}>
      <h3 id={heading} className="text-sm font-semibold">
        {t(`exclusions.reason.${reason}`, { defaultValue: reason })} <span className="font-normal text-muted-foreground">({count})</span>
      </h3>
      <p className="mb-2 text-sm text-muted-foreground">{t(`exclusions.explain.${reason}`, { defaultValue: '' })}</p>
      <ul className="divide-y divide-border rounded-card border border-border">
        {people.map((person) => {
          const name = pick(person.employee.full_name_ar ?? '', person.employee.full_name_en ?? '') || person.employee.employee_code;
          const fix = exclusionFixOf(reason, person.employee.employee_id, runId, permissions);
          return (
            <li key={person.employee.employee_id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 p-3 text-sm">
              <p className="min-w-0">
                <span className="font-semibold">{name}</span>{' '}
                <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">
                  {person.employee.employee_code}
                </bdi>
                <span className="block text-xs text-muted-foreground">
                  {/* The net of his payslip in this run, for every reason; beside it what a hold kept back, when one did (u811-17). */}
                  {t('exclusions.net')} <Sar halalas={person.net_amount} unit />
                  {/* A held row always names the kept part; `held_amount` null there means nothing was kept (u859-1). */}
                  {person.held_amount || reason === 'SALARY_HELD' ? (
                    <span className="ms-3 inline-block" data-held-amount="">
                      {t('exclusions.held')} {person.held_amount ? <Sar halalas={person.held_amount} unit /> : t('exclusions.heldNothing')}
                    </span>
                  ) : null}
                </span>
                {person.given_back ? (
                  // A cancelled order's release gave the kept part back as a correction of this month (#842).
                  <span className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1" data-given-back="">
                    <Badge tone="success" icon={Undo2Icon}>
                      {t('exclusions.givenBack')}
                    </Badge>
                    <span className="text-xs text-muted-foreground">{t('exclusions.givenBackHint')}</span>
                  </span>
                ) : null}
              </p>
              {fix ? (
                <Button asChild variant="outline" size="sm" className="max-md:h-11">
                  <Link href={fix.href}>
                    {t(`exclusions.fix.${fix.label}`)} <span className="sr-only">({name})</span>
                  </Link>
                </Button>
              ) : (
                <p className="flex items-center gap-1 text-xs text-muted-foreground">
                  <InfoIcon className="size-3.5 shrink-0" aria-hidden="true" />
                  {t('exclusions.noWayIn')}
                </p>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
