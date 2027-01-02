import type { ApiClient, Schemas } from '@datropix/api-client';
import { HistoryIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePick } from '@/modules/approvals/approvalsUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { LockedVersionDialog } from './LockedVersionDialog';
import { type Reopening, reopeningRows, reopeningsOf } from './reopenModel';
import { useRunRights } from '../groupRights';
import '@/modules/payroll/words/run';

type AuditEvent = Schemas['AuditEventView'];

const NOTHING: ClientResult<AuditEvent[]> = { data: [], response: new Response() };

/** Every audit entry of the run's reopenings (a run is reopened a few times at most). */
async function readEvents(client: ApiClient, runId: string): Promise<ClientResult<AuditEvent[]>> {
  const items: AuditEvent[] = [];
  let cursor: string | undefined;
  for (;;) {
    const page = await payrollApi.reopenEvents(client, runId, cursor);
    if (!page.response.ok || !page.data) return { data: undefined, error: page.error, response: page.response };
    items.push(...page.data.items);
    cursor = page.data.page.next_cursor ?? undefined;
    if (!page.data.page.has_more || !cursor) return { data: items, response: page.response };
  }
}

/**
 * On the page of a run that was reopened after its lock (T-0244 S2): how often and when, and while it is open again
 * what is left to do. Who reopened it and why are kept in the audit log only (the reason is never on the run), so they
 * are shown to a reader of the audit log. Each locked version can be read as it was (`reopened-payslips`).
 */
export function ReopenHistory({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const mayReadAudit = permissions.can(PERMISSION.auditRead);
  const mayReadRun = useRunRights(run)('VIEW');
  const [shown, setShown] = useState<number | null>(null);
  const reopenCount = run.reopen_count ?? 0;
  const events = useApiLoad(
    () => (mayReadAudit ? readEvents(client, run.id) : Promise.resolve(NOTHING)),
    // A new reopening adds an entry.
    [client, run.id, mayReadAudit, reopenCount],
  );
  const known = events.state.status === 'ready' ? reopeningsOf(events.state.data) : [];
  const rows = reopeningRows(reopenCount, known);
  const openAgain = run.status !== 'LOCKED';

  return (
    <section aria-labelledby="run-reopenings" className="mb-6 flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h2 id="run-reopenings" className="inline-flex items-center gap-2 font-semibold">
          <HistoryIcon className="size-4" aria-hidden="true" />
          {t('reopen.history.title', { count: reopenCount })}
        </h2>
        {run.reopened_at ? <p className="text-sm text-muted-foreground">{t('reopen.history.last', { at: dates.instant(run.reopened_at) })}</p> : null}
      </div>
      {openAgain ? (
        <InlineMessage tone="warning" role="status">
          <p className="font-semibold">{t('reopen.history.openTitle')}</p>
          <p className="mt-1">{t('reopen.history.openSteps')}</p>
          <p className="mt-1">{t('reopen.history.openEmployees')}</p>
        </InlineMessage>
      ) : null}
      {!mayReadAudit ? (
        <p className="text-sm text-muted-foreground">{t('reopen.history.noAudit')}</p>
      ) : events.state.status === 'failed' ? (
        <div role="alert" className="flex flex-wrap items-center gap-3">
          <InlineMessage tone="danger">{t('reopen.history.failed')}</InlineMessage>
          <Button type="button" variant="outline" size="sm" onClick={events.reload}>
            {t('reopen.history.retry')}
          </Button>
        </div>
      ) : events.state.status === 'loading' ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t('reopen.history.loading')}
        </p>
      ) : null}
      <ol aria-label={t('reopen.history.list')} className="divide-y divide-border rounded-card border border-border">
        {rows.map(({ count, told }) => (
          <li key={count} className="flex flex-col gap-2 px-3 py-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-semibold">{t('reopen.history.nth', { n: count })}</span>
              {mayReadRun ? (
                <Button type="button" variant="outline" size="sm" onClick={() => setShown(count)}>
                  {t('reopen.history.showVersion', { n: count })}
                </Button>
              ) : null}
            </div>
            {told ? <Told one={told} /> : mayReadAudit && events.state.status === 'ready' ? <p className="text-muted-foreground">{t('reopen.history.notInLog')}</p> : null}
          </li>
        ))}
      </ol>
      {shown !== null ? <LockedVersionDialog run={run} count={shown} onClose={() => setShown(null)} /> : null}
    </section>
  );
}

/** What the audit entry of one reopening says. */
function Told({ one }: { one: Reopening }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const who = one.by ? `${pick(one.by.full_name_ar, one.by.full_name_en)} (${one.by.employee_code})` : one.byUser ? t('reopen.history.someone') : t('reopen.history.system');
  return (
    <dl className="grid gap-x-6 gap-y-2 sm:grid-cols-2">
      <div>
        <dt className="text-xs text-muted-foreground">{t('reopen.history.when')}</dt>
        <dd>{dates.instant(one.at)}</dd>
      </div>
      <div>
        <dt className="text-xs text-muted-foreground">{t('reopen.history.who')}</dt>
        <dd>{who}</dd>
      </div>
      <div className="sm:col-span-2">
        <dt className="text-xs text-muted-foreground">{t('reopen.history.why')}</dt>
        <dd dir="auto" className="break-words whitespace-pre-line">{one.reason ?? t('reopen.history.noReason')}</dd>
      </div>
      {one.bankFileAcknowledged ? (
        <div className="sm:col-span-2">
          <dt className="text-xs text-muted-foreground">{t('reopen.history.bank')}</dt>
          <dd>{t('reopen.history.bankAcknowledged')}</dd>
        </div>
      ) : null}
    </dl>
  );
}
