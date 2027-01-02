import { ArrowRightIcon, EllipsisVerticalIcon, EyeIcon, SendIcon } from 'lucide-react';
import { type KeyboardEvent, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, ErrorState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { approvalsApi } from '../approvalsApi';
import type { Chain, FormField, RequestForm, RequestType } from '../approvalsTypes';
import { FormDialog, Notice, usePick } from '../approvalsUi';
import { APPROVALS_PATHS, DESIGNER_TABS, type DesignerTab, parseDesignerTab } from '../paths';
import { DeleteDraftDialog, ToggleDialog } from '../RequestTypesPage';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { AfterTab } from './AfterTab';
import { AudienceTab } from './AudienceTab';
import { TypeStatusBadge, isBuiltIn, isDeletableDraft, typeStatus } from './designerUi';
import { FormTab } from './FormTab';
import { previewFields } from './formModel';
import { GeneralTab } from './GeneralTab';
import { NewTypeDialog } from './NewTypeDialog';
import { PathsTab } from './PathsTab';
import { PreviewDialog } from './PreviewDialog';
import { PublishDialog } from './PublishDialog';
import { TestTab } from './TestTab';

type Dialog = 'preview' | 'publish' | 'discard' | 'copy' | 'toggle' | 'delete' | null;

/** Shared with every tab: the type, its draft form and its paths, and how to refresh them after a save. */
export interface DesignerContext {
  type: RequestType;
  form: RequestForm | null;
  /** Fields stored on a built-in type before (T-0236): kept and shown, used by nothing. `form` is null there. */
  unusedFields: readonly FormField[];
  chains: readonly Chain[];
  /** The type changed on the server (save of a tab, publish): reload the list entry. */
  reloadType: () => void;
  /** The draft form was saved: keep the server's copy (new keys). */
  setForm: (form: RequestForm) => void;
  setChains: (chains: Chain[]) => void;
  /** Someone else changed a path (409 STALE_VERSION): read them all again. */
  reloadChains: () => void;
  /** A tab reports unsaved edits (shown on the tab and before publishing). */
  setDirty: (tab: DesignerTab, dirty: boolean) => void;
  notify: (text: string) => void;
}

/**
 * `/admin/request-types/<id>` — the request type designer (spec 10 §3). Header with status, version,
 * preview and publish; a bar when a published type has unpublished edits; six deep-linkable tabs
 * (`?tab=`). The old link to a type's approval paths still lands here (built-in types open on «المسارات»).
 */
export function RequestTypeDesigner({ id }: { id: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const search = useLocationSearch();
  // One type, not the whole list (s383-8).
  const types = useApiLoad(() => approvalsApi.getRequestType(client, id), [client, id]);
  const form =useApiLoad(() => approvalsApi.getForm(client, id, 'draft'), [client, id]);
  const chains = useApiLoad(() => approvalsApi.listChains(client, id), [client, id]);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [dirty, setDirtyState] = useState<Partial<Record<DesignerTab, boolean>>>({});
  const [visited, setVisited] = useState<ReadonlySet<DesignerTab>>(() => new Set());
  const tabRefs = useRef<Partial<Record<DesignerTab, HTMLButtonElement | null>>>({});

  if (!permissions.can(PERMISSION.approvalsTypeManage)) {
    return (
      <>
        <PageHeader title={t('types.title')} />
        <DeniedState />
      </>
    );
  }
  if (types.state.status === 'loading' || chains.state.status === 'loading' || form.state.status === 'loading') {
    return <LoadingState lines={8} />;
  }
  if (types.state.status === 'failed') {
    if (types.state.failure.code === 'NOT_FOUND') return <ErrorState code="NOT_FOUND" title={t('chains.typeNotFound')} />;
    return <ApiFailureState failure={types.state.failure} onRetry={types.reload} />;
  }
  const type = types.state.data;
  if (chains.state.status === 'failed') return <ApiFailureState failure={chains.state.failure} onRetry={chains.reload} />;
  // A type without any form yet (built-in, nothing added) answers 404 → an empty draft.
  if (form.state.status === 'failed' && form.state.failure.code !== 'NOT_FOUND') {
    return <ApiFailureState failure={form.state.failure} onRetry={form.reload} />;
  }

  const storedForm = form.state.status === 'ready' ? form.state.data : null;
  const status = typeStatus(type);
  const builtIn = isBuiltIn(type);
  const draftForm = type.takes_fields ? storedForm : null;
  const tab = parseDesignerTab(search) ?? (builtIn ? 'paths' : 'general');
  const shownTabs = new Set([...visited, tab]);
  const name = pick(type.name_ar, type.name_en);
  const hasChanges = type.lifecycle === 'PUBLISHED' && type.has_draft_form;
  const canPublish = type.lifecycle === 'DRAFT' || type.has_draft_form;

  const context: DesignerContext = {
    type,
    form: draftForm,
    unusedFields: type.takes_fields ? [] : (storedForm?.fields ?? []),
    chains: chains.state.data.items,
    reloadType: types.reload,
    setForm: (next) => form.setData(next),
    setChains: (items) => {
      if (chains.state.status === 'ready') chains.setData({ ...chains.state.data, items });
    },
    reloadChains: chains.reload,
    setDirty: (which, value) => setDirtyState((prev) => (prev[which] === value ? prev : { ...prev, [which]: value })),
    notify: setNotice,
  };

  function select(next: DesignerTab, focus = false) {
    setVisited((prev) => new Set([...prev, tab]));
    navigate(APPROVALS_PATHS.type(id, next), { replace: true });
    if (focus) requestAnimationFrame(() => tabRefs.current[next]?.focus());
  }

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const rtl = document.documentElement.dir === 'rtl';
    const forward = rtl ? 'ArrowLeft' : 'ArrowRight';
    const back = rtl ? 'ArrowRight' : 'ArrowLeft';
    let next: number | null = null;
    if (event.key === forward) next = (index + 1) % DESIGNER_TABS.length;
    else if (event.key === back) next = (index - 1 + DESIGNER_TABS.length) % DESIGNER_TABS.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = DESIGNER_TABS.length - 1;
    if (next === null) return;
    event.preventDefault();
    select(DESIGNER_TABS[next]!, true);
  }

  const dirtyTabs = DESIGNER_TABS.filter((key) => dirty[key]);

  return (
    <>
      <Link href={APPROVALS_PATHS.types} className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('chains.back')}
      </Link>
      <PageHeader
        title={name}
        subtitle={
          <span className="flex flex-wrap items-center gap-2">
            <TypeStatusBadge status={status} />
            {type.published_form_version && type.takes_fields ? <span>{t('rd.version', { n: type.published_form_version })}</span> : null}
            {builtIn ? <span>{t('rd.source.builtin', { module: t(`rd.module.${type.module}`, { defaultValue: type.module ?? '' }) })}</span> : null}
          </span>
        }
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button type="button" variant="outline" onClick={() => setDialog('preview')}>
              <EyeIcon aria-hidden="true" />
              {t('rd.preview')}
            </Button>
            {canPublish ? (
              <Button type="button" onClick={() => setDialog('publish')}>
                <SendIcon aria-hidden="true" />
                {hasChanges ? t('rd.publish_changes') : t('rd.publish_button')}
              </Button>
            ) : null}
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button type="button" size="icon" variant="ghost" aria-label={t('rd.list.actions', { name })}>
                  <EllipsisVerticalIcon aria-hidden="true" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {builtIn ? null : <DropdownMenuItem onSelect={() => setDialog('copy')}>{t('rd.list.copy')}</DropdownMenuItem>}
                {status === 'DRAFT' ? null : (
                  <DropdownMenuItem onSelect={() => setDialog('toggle')}>
                    {status === 'STOPPED' ? t('rd.list.reactivate') : t('rd.list.stop')}
                  </DropdownMenuItem>
                )}
                {isDeletableDraft(type) ? <DropdownMenuItem onSelect={() => setDialog('delete')}>{t('rd.delete_draft')}</DropdownMenuItem> : null}
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        }
      />
      {hasChanges ? (
        <InlineMessage tone="warning" className="mb-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{t('rd.unpublished_changes')}</span>
            <span className="flex flex-wrap gap-2">
              <Button type="button" size="sm" onClick={() => setDialog('publish')}>
                {t('rd.review_publish')}
              </Button>
              <Button type="button" size="sm" variant="outline" onClick={() => setDialog('discard')}>
                {t('rd.discard_changes')}
              </Button>
            </span>
          </div>
        </InlineMessage>
      ) : null}
      {status === 'STOPPED' ? (
        <InlineMessage tone="info" className="mb-4">
          {t('rd.stopped_note')}
        </InlineMessage>
      ) : null}
      <Notice text={notice} />
      <div role="tablist" aria-label={t('rd.tabs')} className="mb-4 flex gap-1 overflow-x-auto border-b border-border">
        {DESIGNER_TABS.map((key, index) => (
          <button
            key={key}
            ref={(element) => {
              tabRefs.current[key] = element;
            }}
            type="button"
            role="tab"
            id={`rd-tab-${key}`}
            aria-selected={tab === key}
            aria-controls={`rd-panel-${key}`}
            tabIndex={tab === key ? 0 : -1}
            onClick={() => select(key)}
            onKeyDown={(event) => onTabKey(event, index)}
            className={cn(
              'min-h-(--control-height) shrink-0 border-b-2 px-3 text-sm font-medium whitespace-nowrap outline-none focus-visible:ring-2 focus-visible:ring-ring',
              tab === key ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
            )}
          >
            {t(`rd.tab.${key}`)}
            {dirty[key] ? (
              <>
                {' '}
                <span aria-hidden="true">•</span>
                <span className="sr-only">{t('rd.unsaved_suffix')}</span>
              </>
            ) : null}
          </button>
        ))}
      </div>
      {DESIGNER_TABS.filter((key) => shownTabs.has(key)).map((key) => (
        <div key={key} role="tabpanel" id={`rd-panel-${key}`} aria-labelledby={`rd-tab-${key}`} hidden={tab !== key} tabIndex={0} className="outline-none">
          {key === 'general' ? <GeneralTab context={context} /> : null}
          {key === 'form' ? <FormTab context={context} /> : null}
          {key === 'audience' ? <AudienceTab context={context} /> : null}
          {key === 'paths' ? <PathsTab context={context} /> : null}
          {key === 'after' ? <AfterTab context={context} /> : null}
          {key === 'test' ? <TestTab context={context} /> : null}
        </div>
      ))}
      {dialog === 'preview' ? (
        <PreviewDialog type={type} version="draft" fields={previewFields(draftForm?.fields ?? [])} onClose={() => setDialog(null)} />
      ) : null}
      {dialog === 'publish' ? (
        <PublishDialog
          type={type}
          dirtyTabs={dirtyTabs}
          draftFields={draftForm?.fields ?? []}
          chains={chains.state.data.items}
          onClose={() => setDialog(null)}
          onPublished={() => {
            setDialog(null);
            setNotice(t('rd.publish.done'));
            types.reload();
            form.reload();
          }}
        />
      ) : null}
      {dialog === 'discard' ? (
        <DiscardDialog
          type={type}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            setNotice(t('rd.discarded'));
            types.reload();
            form.reload();
          }}
        />
      ) : null}
      {dialog === 'copy' ? (
        <NewTypeDialog
          types={[type]}
          copyFrom={type}
          onClose={() => setDialog(null)}
          onCreated={(created) => {
            setDialog(null);
            navigate(APPROVALS_PATHS.type(created.id, 'form'));
          }}
        />
      ) : null}
      {dialog === 'toggle' ? (
        <ToggleDialog
          type={type}
          onClose={() => setDialog(null)}
          onDone={(updated) => {
            setDialog(null);
            setNotice(updated.enabled ? t('rd.list.reactivated') : t('rd.list.stopped'));
            types.reload();
          }}
        />
      ) : null}
      {dialog === 'delete' ? (
        <DeleteDraftDialog
          type={type}
          onClose={() => setDialog(null)}
          onDone={() => navigate(APPROVALS_PATHS.types, { replace: true })}
        />
      ) : null}
    </>
  );
}

/** «تجاهل التعديلات»: drops the unpublished draft; employees keep the published version. */
function DiscardDialog({ type, onClose, onDone }: { type: RequestType; onClose: () => void; onDone: () => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(async () => {
      const result = await approvalsApi.discardFormDraft(client, type.id);
      return { ...result, data: result.response.ok ? true : undefined };
    });
    setSaving(false);
    if (outcome.ok) onDone();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('rd.discard_changes')}
      description={t('rd.discard_confirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('rd.discard_changes')}
      submitVariant="destructive"
    />
  );
}
