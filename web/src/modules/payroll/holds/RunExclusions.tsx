import { InfoIcon, Undo2Icon } from 'lucide-react';
import { useId, useMemo } from 'react';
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
import { type ExcludedPerson, type ExclusionReason, type RunExclusions as RunExclusionList, exclusionFixOf, exclusionsProblemOf } from './holdsModel';

/** The people the calculated run does not pay, read again with every calculation; the table's tabs know them from here too. */
export function useRunExclusions({ id, calculated_at: calculatedAt }: Pick<PayrollRun, 'id' | 'calculated_at'>) {
  const client = useApiClient();
  const { state, reload } = useApiLoad<RunExclusionList | null>(
    () => (calculatedAt ? holdsApi.exclusions(client, id) : Promise.resolve({ data: null, response: new Response() })),
    [client, id, calculatedAt],
  );
  const problem = state.status === 'failed' ? exclusionsProblemOf(state.failure) : null;
  const data = state.status === 'ready' ? state.data : null;
  return {
    state,
    reload,
    /** Null = not known: still read, not this reader's, or failed. */
    ids: useMemo(() => (data ? new Set(data.groups.flatMap(({ people }) => people.map(({ employee }) => employee.employee_id))) : null), [data]),
    total: data?.total ?? null,
    /** Read, but it failed: said where the list would be. 403: not his to read; not calculated: the page itself says so. */
    failed: problem === 'failed',
  };
}

export type LoadedExclusions = ReturnType<typeof useRunExclusions>;

/** The left-out people (T-0244 S7), grouped by the reason the calculation stored, each with the place to put it right. */
export function RunExclusions({ run, exclusions, outdated }: { run: Pick<PayrollRun, 'id'>; exclusions: LoadedExclusions; /** Changed after the calculation. */ outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const { state, reload } = exclusions;
  if (state.status === 'loading') return <LoadingState lines={2} label={t('exclusions.loading')} />;
  if (state.status === 'failed') {
    return (
      <div role="alert" className="flex flex-wrap items-center gap-3">
        <InlineMessage tone="danger">{t('exclusions.failed')}</InlineMessage>
        <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={reload}>
          {t('exclusions.retry')}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-4" data-run-exclusions="">
      {outdated ? (
        <InlineMessage tone="warning" role="status">
          {t('exclusions.outdated')}
        </InlineMessage>
      ) : null}
      {state.data?.total === 0 ? <p className="text-sm text-muted-foreground">{t('runPage.nobodyLeftOut')}</p> : null}
      {(state.data?.groups ?? []).map((group) => (
        <ReasonGroup key={group.reason} reason={group.reason} count={group.count} people={group.people} runId={run.id} />
      ))}
    </div>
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
