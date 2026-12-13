import { CircleAlertIcon, CircleXIcon, MinusIcon, PencilIcon, PlusIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '../approvalsApi';
import type { Chain, FormChange, FormField, PublishIssue, RequestType } from '../approvalsTypes';
import { usePick } from '../approvalsUi';
import type { DesignerTab } from '../paths';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { issueKey, issueTarget } from './formModel';

/**
 * «مراجعة ونشر» (spec 10 §3.7): the server's check (blocking ✗, warnings ⚠), the changes since the last
 * version, and [نشر الإصدار {n}]. Publishing sends the version the admin reviewed: if the draft changed in
 * between (409) the check runs again. Open requests keep their version and path.
 */
export function PublishDialog({
  type,
  dirtyTabs,
  draftFields,
  chains,
  onClose,
  onPublished,
}: {
  type: RequestType;
  dirtyTabs: readonly DesignerTab[];
  draftFields: readonly FormField[];
  chains: readonly Chain[];
  onClose: () => void;
  onPublished: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const check = useApiLoad(() => approvalsApi.checkPublish(client, type.id), [client, type.id]);
  const [publishing, setPublishing] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [stale, setStale] = useState(false);
  const name = pick(type.name_ar, type.name_en);

  // Labels of removed fields come from the published version.
  const removed = check.state.status === 'ready' && check.state.data.changes.some((change) => change.kind === 'REMOVED');
  const [published, setPublished] = useState<readonly FormField[]>([]);
  useEffect(() => {
    if (!removed || !type.published_form_version) return;
    let live = true;
    void callApi(() => approvalsApi.getForm(client, type.id, 'published')).then((outcome) => {
      if (live && outcome.ok) setPublished(outcome.data.fields);
    });
    return () => {
      live = false;
    };
  }, [removed, client, type.id, type.published_form_version]);

  const fieldName = (key: string) => {
    const field = draftFields.find((candidate) => candidate.key === key) ?? published.find((candidate) => candidate.key === key);
    return field ? pick(field.label_ar, field.label_en) : key;
  };
  const issueText = (issue: PublishIssue, warning: boolean) => {
    const target = issueTarget(issue.path);
    const path = target.chainId ? (chains.find((chain) => chain.id === target.chainId)?.name ?? '') : '';
    const field = target.fieldIndex !== undefined ? draftFields[target.fieldIndex] : undefined;
    return t(issueKey(issue, warning), {
      path,
      field: field ? pick(field.label_ar, field.label_en) : '',
      code: issue.code,
    });
  };
  const changeText = (change: FormChange) => t(`rd.publish.change.${change.kind}`, { name: fieldName(change.field_key) });

  async function publish() {
    if (check.state.status !== 'ready') return;
    setFailure(null);
    setStale(false);
    setPublishing(true);
    const outcome = await callApi(() => approvalsApi.publish(client, type.id, check.state.status === 'ready' ? check.state.data.next_version : 0));
    setPublishing(false);
    if (outcome.ok) {
      onPublished();
      return;
    }
    if (outcome.failure.code === 'CONFLICT') {
      setStale(true);
      check.reload();
      return;
    }
    setFailure(outcome.failure);
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !publishing ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')} className="max-w-2xl">
        <DialogTitle>{t('rd.publish.title', { name })}</DialogTitle>
        <DialogDescription>{t('chains.appliesNew')}</DialogDescription>
        {dirtyTabs.length > 0 ? (
          <InlineMessage tone="warning" role="alert">
            {t('rd.publish.unsaved', { tabs: dirtyTabs.map((tab) => t(`rd.tab.${tab}`)).join('، ') })}
          </InlineMessage>
        ) : null}
        {stale ? (
          <InlineMessage tone="warning" role="alert">
            {t('rd.publish.stale')}
          </InlineMessage>
        ) : null}
        {check.state.status === 'loading' ? (
          <LoadingState lines={4} />
        ) : check.state.status === 'failed' ? (
          <ApiFailureState failure={check.state.failure} onRetry={check.reload} />
        ) : (
          <div className="flex flex-col gap-4">
            {check.state.data.errors.length > 0 ? (
              <section aria-labelledby="rd-publish-errors">
                <h3 id="rd-publish-errors" className="mb-2 text-sm font-semibold">
                  {t('rd.publish.errors_title')}
                </h3>
                <ul className="flex flex-col gap-2">
                  {check.state.data.errors.map((issue, index) => (
                    <li key={index} className="flex items-start gap-2 text-sm text-danger-fg">
                      <CircleXIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
                      <span>
                        <span className="sr-only">{t('rd.publish.blocking')} </span>
                        {issueText(issue, false)}
                      </span>
                    </li>
                  ))}
                </ul>
              </section>
            ) : (
              <InlineMessage tone="success">{t('rd.publish.ready')}</InlineMessage>
            )}
            {check.state.data.warnings.length > 0 ? (
              <section aria-labelledby="rd-publish-warnings">
                <h3 id="rd-publish-warnings" className="mb-2 text-sm font-semibold">
                  {t('rd.publish.warnings_title')}
                </h3>
                <ul className="flex flex-col gap-2">
                  {check.state.data.warnings.map((issue, index) => (
                    <li key={index} className="flex items-start gap-2 text-sm text-warning-fg">
                      <CircleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
                      <span>
                        <span className="sr-only">{t('rd.publish.warning')} </span>
                        {issueText(issue, true)}
                      </span>
                    </li>
                  ))}
                </ul>
              </section>
            ) : null}
            <section aria-labelledby="rd-publish-changes">
              <h3 id="rd-publish-changes" className="mb-2 text-sm font-semibold">
                {t('rd.publish.changes_title')}
              </h3>
              {check.state.data.changes.length === 0 ? (
                <p className="text-sm text-muted-foreground">{t('rd.publish.no_field_changes')}</p>
              ) : (
                <ul className="flex flex-col gap-1">
                  {check.state.data.changes.map((change, index) => {
                    const Icon = change.kind === 'ADDED' ? PlusIcon : change.kind === 'REMOVED' ? MinusIcon : PencilIcon;
                    return (
                      <li key={index} className="flex items-center gap-2 text-sm">
                        <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                        {changeText(change)}
                      </li>
                    );
                  })}
                </ul>
              )}
            </section>
            {failure ? <SaveFailureMessage failure={failure} /> : null}
          </div>
        )}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={publishing}>
            {t('rd.publish.back')}
          </Button>
          <Button
            type="button"
            disabled={publishing || check.state.status !== 'ready' || check.state.data.errors.length > 0}
            onClick={() => void publish()}
          >
            {publishing
              ? t('rd.publish.publishing')
              : t('rd.publish.do', { n: check.state.status === 'ready' ? check.state.data.next_version : (type.published_form_version ?? 0) + 1 })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
