import { TriangleAlertIcon } from 'lucide-react';
import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField, usePick } from '@/modules/approvals/approvalsUi';
import { AffectedRequests, useRequestsOutcomeText } from './AffectedRequests';
import { useDaysLabel } from './PatternsPage';
import { ConflictLists, LegalExceptionFields, RefusedConflictsMessage } from './PublishConflicts';
import { exceptionRefusal, mayPublish, publishInput, refusedConflicts } from './rosterToolsModel';
import { scheduleApi } from './scheduleApi';
import { isoWeekday, warningMessage } from './scheduleModel';
import type { RosterAssignment, RosterScopeInput, WorkPattern } from './scheduleTypes';
import { RefusalMessage, useMessage } from './scheduleUi';
import { useScheduleTranslation } from './useScheduleTranslation';

/**
 * «مراجعة ونشر الجدول» (spec ux/07 §5): the preview of the drafts in the range and filter, the labour-law
 * warnings of the patterns (never blocking), the conflicts across days (T-0262 S1: a legal one blocks unless an
 * approved exception is recorded with its reason, audited by the server), the requests on days that lose their shift
 * (T-0262 S3: waiting ones are closed, approved ones stay), notify on/off, then publish in one batch.
 */
export function PublishDialog({
  scope,
  patterns,
  employeeName,
  unitName,
  unitDraftsLeftOut = false,
  searchNarrowed = false,
  onClose,
  onPublished,
}: {
  scope: RosterScopeInput;
  patterns: ReadonlyMap<string, WorkPattern>;
  employeeName: (id: string) => string;
  unitName: (id: string) => string;
  /** A work-location or «unassigned» filter is on: the server leaves drafts made for a whole org unit out. */
  unitDraftsLeftOut?: boolean;
  /** The scope names the people of the employee search result (`employee_ids`); unit drafts are then left out too. */
  searchNarrowed?: boolean;
  onClose: () => void;
  onPublished: (text: string) => void;
}) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const message = useMessage();
  const daysLabel = useDaysLabel();
  const requestsText = useRequestsOutcomeText();
  const preview = useApiLoad(() => scheduleApi.previewPublish(client, scope), [client, JSON.stringify(scope)]);
  const [notify, setNotify] = useState(true);
  const [accept, setAccept] = useState(false);
  const [reason, setReason] = useState('');
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const range = t('common.range', { from: dates.civil(scope.from), to: dates.civil(scope.to) });
  const data = preview.state.status === 'ready' ? preview.state.data : null;
  const choice = { notify, accept, reason };
  const refused = failure ? refusedConflicts(failure) : [];
  const reasonRefusal = failure ? exceptionRefusal(failure) : null;
  const ready = mayPublish(data, choice);

  async function publish() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => scheduleApi.publish(client, publishInput(scope, data, choice)));
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      // A legal conflict that appeared after the review: read the preview again, so the list and the switch show it.
      if (refusedConflicts(outcome.failure).length > 0) preview.reload();
      return;
    }
    onPublished(
      [t('publish.done', { count: outcome.data.published }), t('publish.notified', { count: outcome.data.notified }), ...requestsText(outcome.data)].join(' '),
    );
  }

  function changeText(change: RosterAssignment): string {
    const who = change.employee_id ? employeeName(change.employee_id) : t('publish.change.unit', { name: unitName(change.org_unit_id ?? '') });
    const pattern = change.shift_id ? patterns.get(change.shift_id) : undefined;
    const name = pattern ? pick(pattern.name_ar, pattern.name_en) : t('publish.change.unknownPattern');
    const value = change.rest_day
      ? t('publish.change.rest')
      : change.kind === 'TEMPORARY'
        ? pattern
          ? t('publish.change.temporary', { name })
          : t('publish.change.custom')
        : t('publish.change.standing', { name });
    const span = t('common.range', {
      from: dates.civil(change.effective_from),
      to: change.effective_to ? dates.civil(change.effective_to) : t('common.openEnded'),
    });
    return t('publish.change.line', { name: who, range: span, value });
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')} className="max-w-2xl">
        <DialogTitle>{t('publish.title', { range })}</DialogTitle>
        {preview.state.status === 'loading' ? (
          <>
            <DialogDescription>{t('publish.loading')}</DialogDescription>
            <LoadingState lines={4} />
          </>
        ) : preview.state.status === 'failed' ? (
          <>
            <DialogDescription className="sr-only">{t('publish.loading')}</DialogDescription>
            <RefusalMessage failure={preview.state.failure} />
            <Button type="button" variant="outline" onClick={preview.reload}>
              {t('common.retry')}
            </Button>
          </>
        ) : data && data.changes.length === 0 ? (
          <>
            <DialogDescription>{t(unitDraftsLeftOut || searchNarrowed ? 'publish.noneInFilter' : 'publish.none')}</DialogDescription>
            {unitDraftsLeftOut ? <InlineMessage>{t('publish.unitDraftsNote')}</InlineMessage> : null}
            {searchNarrowed ? <InlineMessage>{t('publish.searchScopeNote')}</InlineMessage> : null}
          </>
        ) : data ? (
          <>
            <DialogDescription>
              {t('publish.summary', {
                changes: t('publish.changes', { count: data.changes.length }),
                employees: t('common.employees', { count: data.employees }),
              })}
            </DialogDescription>
            {unitDraftsLeftOut ? <InlineMessage>{t('publish.unitDraftsNote')}</InlineMessage> : null}
            {searchNarrowed ? <InlineMessage>{t('publish.searchScopeNote')}</InlineMessage> : null}
            <ConflictLists conflicts={data.conflicts} employeeName={employeeName} />
            {data.warnings.length > 0 ? (
              <InlineMessage tone="warning" role="status">
                <p className="flex items-center gap-2 font-medium">
                  <TriangleAlertIcon className="size-4 shrink-0" aria-hidden="true" />
                  {t('publish.warnings', { count: data.warnings.length })}
                </p>
                <ul className="mt-1 list-disc ps-5">
                  {data.warnings.map((warning, index) => (
                    <li key={`${warning.employee_id}-${warning.date}-${warning.code}-${index}`}>
                      {t('publish.warningLine', {
                        name: employeeName(warning.employee_id),
                        date: dates.civil(warning.date),
                        reason: message(warningMessage(warning.code, isoWeekday(warning.date))),
                      })}
                    </li>
                  ))}
                </ul>
                <p className="mt-1 text-xs">{t('publish.warningsNote')}</p>
              </InlineMessage>
            ) : null}
            <AffectedRequests requests={data.affected_requests} employeeName={employeeName} />
            <section aria-label={t('publish.changesCaption')}>
              <ul className="flex max-h-72 flex-col gap-2 overflow-y-auto text-sm">
                {data.changes.map((change) => (
                  <li key={change.id} className="rounded-input border border-dashed border-border px-3 py-2">
                    <p>{changeText(change)}</p>
                    {change.weekdays && change.weekdays.length > 0 && change.weekdays.length < 7 ? (
                      <p className="text-xs text-muted-foreground">{t('publish.change.days', { days: daysLabel(change.weekdays) })}</p>
                    ) : null}
                    {change.note ? <p className="text-xs text-muted-foreground">{t('publish.change.note', { note: change.note })}</p> : null}
                    {change.change_reason ? (
                      <p className="text-xs text-warning-fg">{t('publish.change.past', { reason: change.change_reason })}</p>
                    ) : null}
                  </li>
                ))}
              </ul>
            </section>
            <div className="flex flex-col gap-1">
              <CheckboxField name="notify" label={t('publish.notify')} checked={notify} onChange={setNotify} />
              <p className="text-xs text-muted-foreground">{t('publish.notifyHint')}</p>
            </div>
            {data.blocked ? (
              <LegalExceptionFields
                accept={accept}
                reason={reason}
                serverProblem={reasonRefusal}
                disabled={busy}
                onAccept={(on) => {
                  setAccept(on);
                  if (reasonRefusal) setFailure(null);
                }}
                onReason={(text) => {
                  setReason(text);
                  if (reasonRefusal) setFailure(null);
                }}
              />
            ) : null}
            {data.blocked && !ready ? <p className="text-xs font-medium text-danger-fg">{t('publish.exception.needed')}</p> : null}
          </>
        ) : null}
        {failure && refused.length > 0 ? <RefusedConflictsMessage refused={refused} employeeName={employeeName} /> : null}
        {failure && refused.length === 0 && !(reasonRefusal && data?.blocked) ? <RefusalMessage failure={failure} /> : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
            {t('publish.back')}
          </Button>
          <Button type="button" variant={data?.blocked ? 'destructive' : 'default'} onClick={() => void publish()} disabled={busy || !ready}>
            {busy ? t('publish.publishing') : data?.blocked ? t('publish.exception.do') : t('publish.do', { count: data?.changes.length ?? 0 })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
