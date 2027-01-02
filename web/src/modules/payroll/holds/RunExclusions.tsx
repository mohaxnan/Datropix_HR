import { ArrowRightLeftIcon, InfoIcon, Undo2Icon } from 'lucide-react';
import { useMemo } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { holdsApi } from './holdsApi';
import { type ExcludedPerson, type ExclusionReason, type RunExclusions as RunExclusionList, exclusionFixOf, exclusionsProblemOf } from './holdsModel';
import { useRecordRights } from '../groupRights';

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

/**
 * The left-out people (T-0244 S7), in the server's order of the reasons the calculation stored: each with his reason, what
 * to do about it, and the place to do it. A held salary is paid again from here by who may do it (T-0278 S4).
 */
export function RunExclusions({
  run,
  exclusions,
  outdated,
  onPayAgain,
  onMove = null,
}: {
  run: Pick<PayrollRun, 'id'>;
  exclusions: LoadedExclusions;
  /** Changed after the calculation. */
  outdated: boolean;
  /** Ends the hold of a salary; null = not in this run, or not this reader. */
  onPayAgain: ((person: { id: string; name: string }) => void) | null;
  /** To another pay group from the next month on; null = there is none, or not this reader. */
  onMove?: ((person: { id: string; code: string; name: string }) => void) | null;
}) {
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
  const groups = state.data?.groups ?? [];
  return (
    <>
      {outdated ? (
        <InlineMessage tone="warning" role="status">
          {t('exclusions.outdated')}
        </InlineMessage>
      ) : null}
      {state.data?.total === 0 ? <p className="text-sm text-muted-foreground">{t('runPage.nobodyLeftOut')}</p> : null}
      {groups.length > 0 ? (
        <table data-own-rows="" data-run-exclusions="" className="w-full text-sm">
          <caption className="sr-only">{t('exclusions.titleBare')}</caption>
          <thead>
            <tr className="border-b border-border text-muted-foreground">
              <th scope="col" className="py-2 pe-3 text-start font-medium">
                {t('runPage.table.name')}
              </th>
              <th scope="col" className="py-2 text-start font-medium">
                {t('tools.leftOut.reason')}
              </th>
            </tr>
          </thead>
          <tbody>
            {groups.flatMap(({ reason, people }) =>
              people.map((person) => <PersonRow key={person.employee.employee_id} reason={reason} person={person} runId={run.id} onPayAgain={reason === 'SALARY_HELD' ? onPayAgain : null} onMove={onMove} />),
            )}
          </tbody>
        </table>
      ) : null}
    </>
  );
}

function PersonRow({ reason, person, runId, onPayAgain, onMove }: { reason: ExclusionReason; person: ExcludedPerson; runId: string; onPayAgain: ((person: { id: string; name: string }) => void) | null; onMove: ((person: { id: string; code: string; name: string }) => void) | null }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const permissions = useRecordRights();
  const { employee_id: id, employee_code: code } = person.employee;
  const name = pick(person.employee.full_name_ar ?? '', person.employee.full_name_en ?? '') || code;
  const fix = exclusionFixOf(reason, id, runId, permissions);
  const muted = 'mt-1 text-xs text-muted-foreground';
  return (
    <tr data-exclusion-reason={reason} className="border-b border-border">
      <th scope="row" className="w-2/5 py-3 pe-3 text-start align-top font-semibold wrap-anywhere">
        {name}
        {name === code ? null : (
          <bdi dir="ltr" className="block text-start font-normal text-muted-foreground rtl:text-end">
            {code}
          </bdi>
        )}
      </th>
      <td className="py-3 align-top">
        <div className="flex items-start justify-between gap-2">
          <p className="min-w-0">{t(`exclusions.reason.${reason}`, { defaultValue: reason })}</p>
          {onPayAgain ? (
            <Button type="button" variant="ghost" size="sm" className="-my-1.5 max-md:h-11" onClick={() => onPayAgain({ id, name })}>
              {t('tools.leftOut.payAgain')} <span className="sr-only">({name})</span>
            </Button>
          ) : null}
        </div>
        <p className={muted}>{t(`exclusions.explain.${reason}`, { defaultValue: '' })}</p>
        <p className={muted}>
          {/* The net of his payslip in this run, for every reason; beside it what a hold kept back, when one did (u811-17). */}
          {t('exclusions.net')} <Sar halalas={person.net_amount} unit />
        </p>
        {/* A held row always names the kept part; `held_amount` null there means nothing was kept (u859-1). */}
        {person.held_amount || reason === 'SALARY_HELD' ? (
          <p className={muted} data-held-amount="">
            {t('exclusions.held')} {person.held_amount ? <Sar halalas={person.held_amount} unit /> : t('exclusions.heldNothing')}
          </p>
        ) : null}
        {person.given_back ? (
          // A cancelled order's release gave the kept part back as a correction of this month (#842).
          <div className="mt-2" data-given-back="">
            <Badge tone="success" icon={Undo2Icon}>
              {t('exclusions.givenBack')}
            </Badge>
            <p className={muted}>{t('exclusions.givenBackHint')}</p>
          </div>
        ) : null}
        {fix ? (
          <Button asChild variant="outline" size="sm" className="mt-2 max-md:h-11">
            <Link href={fix.href}>
              {t(`exclusions.fix.${fix.label}`)} <span className="sr-only">({name})</span>
            </Link>
          </Button>
        ) : (
          <p className="mt-2 flex items-center gap-1 text-xs text-muted-foreground">
            <InfoIcon className="size-3.5 shrink-0" aria-hidden="true" />
            {t('exclusions.noWayIn')}
          </p>
        )}
        {onMove ? (
          <Button type="button" variant="ghost" size="sm" className="mt-2 max-md:h-11" aria-haspopup="dialog" onClick={() => onMove({ id, code, name })}>
            <ArrowRightLeftIcon aria-hidden="true" />
            {t('exclusions.move')} <span className="sr-only">({name})</span>
          </Button>
        ) : null}
      </td>
    </tr>
  );
}
