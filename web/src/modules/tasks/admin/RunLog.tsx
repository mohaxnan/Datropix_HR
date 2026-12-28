import { HistoryIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { LoadMore, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { tasksApi } from '../tasksApi';
import { taskHref } from '../tasksModel';
import { Ltr, StateBadge } from '../tasksUi';
import { useTasksTranslation } from '../useTasksTranslation';
import type { TaskRule, TaskRuleRun, TaskRuleStep } from './ruleModel';
import { useTitleText } from './useRuleLookups';

const LIMIT = 50;

/** Done tasks of those that opened, as the contract defines it; null when nothing opened. */
function runProgress(run: TaskRuleRun): { done: number; total: number } | null {
  const opened = run.steps.filter((step) => step.outcome === 'OPENED');
  return opened.length > 0 ? { done: opened.filter((step) => step.task_state === 'DONE').length, total: opened.length } : null;
}

export function RunProgress({ run }: { run: TaskRuleRun }) {
  const { t } = useTasksTranslation();
  const progress = runProgress(run);
  return progress ? <p className="text-sm font-medium">{t('log.progress', progress)}</p> : null;
}

function Step({ step }: { step: TaskRuleStep }) {
  const { t } = useTasksTranslation();
  const titleText = useTitleText();
  const before = (step.after_line ?? 0) + 1;
  return (
    <li className="flex gap-2">
      <span className="flex size-6 shrink-0 items-center justify-center rounded-full border border-border bg-muted text-xs font-medium tabular-nums">{step.line + 1}</span>
      <span className="flex min-w-0 flex-col gap-1">
        <span className="font-medium break-words">{step.title ? titleText(step.title) : t('rule.step_template')}</span>
        {step.outcome === 'OPENED' ? (
          <span className="flex flex-wrap items-center gap-2">
            {step.task_id && step.task_number ? (
              <Link href={taskHref(step.task_id)} className="text-primary underline-offset-4 hover:underline">
                <Ltr>{step.task_number}</Ltr>
              </Link>
            ) : null}
            {step.task_state ? <StateBadge state={step.task_state} /> : <span className="text-muted-foreground">{t('log.opened')}</span>}
          </span>
        ) : (
          <span className="text-muted-foreground">{t(`log.step.${step.outcome}`, { n: before, defaultValue: t('log.step.other') })}</span>
        )}
        {step.note === 'ASSIGNEE_FALLBACK' ? <span className="text-muted-foreground">{t('log.fallback')}</span> : null}
      </span>
    </li>
  );
}

/** What one rule did for one request: each step and why it opened or not. */
export function RunBody({ run }: { run: TaskRuleRun }) {
  const { t } = useTasksTranslation();
  if (run.outcome === 'NOT_MATCHED') {
    return <p className="text-sm text-muted-foreground">{t(`log.mismatch.${run.mismatch ?? 'other'}`, { defaultValue: t('log.mismatch.other') })}</p>;
  }
  if (run.steps.length === 0) return <p className="text-sm text-muted-foreground">{t('log.no_steps')}</p>;
  return (
    <ol className="flex flex-col gap-3 text-sm">
      {run.steps.map((step) => (
        <Step key={step.line} step={step} />
      ))}
    </ol>
  );
}

function RunItem({ heading, children }: { heading: ReactNode; children: ReactNode }) {
  return <li className="flex flex-col gap-2 rounded-input border border-border p-3">{heading}{children}</li>;
}

/** On a request: how many of the tasks it opened are done, counted by the server; nothing for whoever may not know it. */
export function RequestProgress({ requestId, refresh }: { requestId: string; refresh: number }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => tasksApi.progress(client, requestId), [client, requestId, refresh]);
  if (state.status === 'failed' && state.failure.kind !== 'denied') return <p className="mb-3 text-sm text-muted-foreground">{t('opened.progress_failed')}</p>;
  if (state.status !== 'ready' || state.data.total === 0) return null;
  return <p className="mb-3 text-sm font-medium">{t('log.progress', { done: state.data.done, total: state.data.total })}</p>;
}

/** On a request, for whoever manages the rules: what each rule did with it. */
export function RequestRuns({ requestId, refresh }: { requestId: string; refresh: number }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { state, reload } = useApiLoad(() => tasksApi.ruleRuns(client, { source_ref: requestId, limit: LIMIT }), [client, requestId, refresh]);
  return (
    <section aria-labelledby="request-runs" className="mt-4 flex flex-col gap-3 border-t border-border pt-4">
      <h3 id="request-runs" className="text-sm font-semibold">
        {t('log.request_title')}
      </h3>
      {state.status === 'loading' ? <LoadingState lines={2} label={t('log.loading')} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' ? (
        state.data.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('log.request_empty')}</p>
        ) : (
          <>
            <ul className="flex flex-col gap-3">
              {state.data.items.map((run) => (
                <RunItem key={run.id} heading={<h4 className="text-sm font-medium">{pick(run.rule.name_ar, run.rule.name_en)}</h4>}>
                  <RunBody run={run} />
                </RunItem>
              ))}
            </ul>
            {state.data.page.has_more ? <p className="text-xs text-muted-foreground">{t('log.more', { n: LIMIT })}</p> : null}
          </>
        )
      ) : null}
    </section>
  );
}

/** The log of one rule, newest first. */
export function RuleLogDrawer({ rule, onClose }: { rule: TaskRule; onClose: () => void }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const runs = usePaged((cursor) => tasksApi.ruleRuns(client, { rule_id: rule.id, limit: LIMIT, cursor }), [client, rule.id]);
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DrawerContent closeLabel={t('common.close')} className="gap-4 overflow-y-auto p-6">
        <div>
          <DialogTitle>{t('log.rule_title', { name: pick(rule.name_ar, rule.name_en) })}</DialogTitle>
          <DialogDescription>{t('log.rule_text')}</DialogDescription>
        </div>
        {runs.state.status === 'loading' ? <LoadingState lines={4} label={t('log.loading')} /> : null}
        {runs.state.status === 'failed' ? <ApiFailureState failure={runs.state.failure} onRetry={runs.reload} headingLevel={3} /> : null}
        {runs.state.status === 'ready' && runs.items.length === 0 ? (
          <EmptyState icon={HistoryIcon} title={t('log.rule_empty')} description={t('log.rule_empty_text')} headingLevel={3} />
        ) : null}
        {runs.items.length > 0 ? (
          <ul className="flex flex-col gap-3">
            {runs.items.map((run) => (
              <RunItem
                key={run.id}
                heading={
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="text-sm font-medium">{dates.instant(run.created_at)}</h3>
                    <Link href={APPROVALS_PATHS.request(run.source_ref)} className="text-sm text-primary underline-offset-4 hover:underline">
                      {t('log.open_request')}
                    </Link>
                  </div>
                }
              >
                <RunProgress run={run} />
                <RunBody run={run} />
              </RunItem>
            ))}
          </ul>
        ) : null}
        <LoadMore hasMore={runs.hasMore} loading={runs.loadingMore} failure={runs.moreFailure} onClick={() => void runs.loadMore()} />
      </DrawerContent>
    </Dialog>
  );
}
