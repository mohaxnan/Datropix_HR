import { CircleAlertIcon, EllipsisVerticalIcon, ListChecksIcon, PlusIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { approvalsApi } from './approvalsApi';
import { CATEGORIES, type RequestCategory, type RequestType } from './approvalsTypes';
import { Badge, FormDialog, Notice, TableRegion, tdClasses, thClasses, usePick } from './approvalsUi';
import {
  type TypeStatus,
  TypeStatusBadge,
  isBuiltIn,
  isDeletableDraft,
  typeStatus,
  useAudienceSummary,
  useNarrow,
  useSourceLabel,
} from './designer/designerUi';
import { NewTypeDialog } from './designer/NewTypeDialog';
import { PreviewDialog } from './designer/PreviewDialog';
import { APPROVALS_PATHS } from './paths';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type SourceFilter = 'all' | 'builtin' | 'custom';
type StatusFilter = 'current' | TypeStatus | 'all';

type Dialog =
  | { kind: 'new'; copyFrom?: RequestType }
  | { kind: 'toggle'; type: RequestType }
  | { kind: 'delete'; type: RequestType }
  | { kind: 'preview'; type: RequestType }
  | null;

/** Lower-case, no Arabic diacritics / tatweel, unified alef / ya / ta marbuta (search both languages). */
function normalise(text: string): string {
  return text
    .toLowerCase()
    .replace(/[ً-ٰٟـ]/g, '')
    .replace(/[أإآ]/g, 'ا')
    .replace(/ى/g, 'ي')
    .replace(/ة/g, 'ه')
    .trim();
}

/**
 * `/admin/request-types` (spec 10 §1) — every request type: built-in and company-defined, with status,
 * audience, field and path counts. Opens the designer; new type, copy, stop / reactivate, preview as an
 * employee, delete a never-published draft. Reached from the settings hub («أنواع الطلبات والموافقات»).
 */
export function RequestTypesPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const narrow = useNarrow();
  const permissions = usePermissions();
  const source = useSourceLabel();
  const audience = useAudienceSummary();
  const { state, reload, setData } = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>('all');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('current');
  const [category, setCategory] = useState<RequestCategory | ''>('');

  if (!permissions.can(PERMISSION.approvalsTypeManage)) {
    return (
      <>
        <PageHeader title={t('types.title')} />
        <DeniedState />
      </>
    );
  }

  const all = state.status === 'ready' ? state.data.items : [];
  const needle = normalise(query);
  const shown = all.filter((type) => {
    const status = typeStatus(type);
    if (statusFilter === 'current' && status === 'STOPPED') return false;
    if (statusFilter !== 'current' && statusFilter !== 'all' && status !== statusFilter) return false;
    if (sourceFilter === 'builtin' && !isBuiltIn(type)) return false;
    if (sourceFilter === 'custom' && isBuiltIn(type)) return false;
    if (category && type.category !== category) return false;
    return !needle || normalise(`${type.name_ar} ${type.name_en}`).includes(needle);
  });
  const hasCustom = all.some((type) => !isBuiltIn(type));

  function replace(type: RequestType) {
    if (state.status !== 'ready') return reload();
    setData({ ...state.data, items: state.data.items.map((item) => (item.id === type.id ? type : item)) });
  }

  const menu = (type: RequestType) => {
    const name = pick(type.name_ar, type.name_en);
    const status = typeStatus(type);
    return (
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button type="button" size="icon" variant="ghost" aria-label={t('rd.list.actions', { name })}>
            <EllipsisVerticalIcon aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onSelect={() => navigate(APPROVALS_PATHS.type(type.id))}>{t('rd.list.open')}</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => navigate(APPROVALS_PATHS.type(type.id, 'after'))}>{t('rd.list.after')}</DropdownMenuItem>
          {isBuiltIn(type) ? null : (
            <DropdownMenuItem onSelect={() => setDialog({ kind: 'new', copyFrom: type })}>{t('rd.list.copy')}</DropdownMenuItem>
          )}
          {status === 'DRAFT' ? null : (
            <DropdownMenuItem onSelect={() => setDialog({ kind: 'toggle', type })}>
              {status === 'STOPPED' ? t('rd.list.reactivate') : t('rd.list.stop')}
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onSelect={() => setDialog({ kind: 'preview', type })}>{t('rd.preview')}</DropdownMenuItem>
          {isDeletableDraft(type) ? (
            <DropdownMenuItem onSelect={() => setDialog({ kind: 'delete', type })}>{t('rd.delete_draft')}</DropdownMenuItem>
          ) : null}
        </DropdownMenuContent>
      </DropdownMenu>
    );
  };

  const flag = (type: RequestType) =>
    !type.publishable ? (
      <Badge tone="warning" icon={CircleAlertIcon}>
        {t('rd.list.not_publishable')}
      </Badge>
    ) : type.has_draft_form ? (
      <Badge tone="warning" icon={CircleAlertIcon}>
        {t('rd.list.unpublished')}
      </Badge>
    ) : null;

  return (
    <>
      <PageHeader
        title={t('types.title')}
        subtitle={t('types.subtitle')}
        actions={
          state.status === 'ready' ? (
            <Button type="button" onClick={() => setDialog({ kind: 'new' })}>
              <PlusIcon aria-hidden="true" />
              {t('rd.new_type')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <>
          <div role="search" className="mb-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Field label={t('rd.list.search')}>
              {(control) => (
                <div className="relative">
                  <SearchIcon className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
                  <Input {...control} type="search" name="search" className="ps-9" value={query} onChange={(e) => setQuery(e.target.value)} />
                </div>
              )}
            </Field>
            <Field label={t('rd.list.source')}>
              {(control) => (
                <Select {...control} name="source" value={sourceFilter} onChange={(e) => setSourceFilter(e.target.value as SourceFilter)}>
                  <option value="all">{t('rd.list.all')}</option>
                  <option value="builtin">{t('rd.list.builtin')}</option>
                  <option value="custom">{t('rd.source.custom')}</option>
                </Select>
              )}
            </Field>
            <Field label={t('rd.list.status')}>
              {(control) => (
                <Select {...control} name="status" value={statusFilter} onChange={(e) => setStatusFilter(e.target.value as StatusFilter)}>
                  <option value="current">{t('rd.list.current')}</option>
                  <option value="PUBLISHED">{t('rd.status.published')}</option>
                  <option value="DRAFT">{t('rd.status.draft')}</option>
                  <option value="STOPPED">{t('rd.status.stopped')}</option>
                  <option value="all">{t('rd.list.all')}</option>
                </Select>
              )}
            </Field>
            <Field label={t('rd.category.label')}>
              {(control) => (
                <Select {...control} name="category" value={category} onChange={(e) => setCategory(e.target.value as RequestCategory | '')}>
                  <option value="">{t('rd.list.all')}</option>
                  {CATEGORIES.map((value) => (
                    <option key={value} value={value}>
                      {t(`rd.category.${value}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          </div>
          {all.length > 0 && !hasCustom && sourceFilter !== 'builtin' ? (
            <EmptyState
              icon={ListChecksIcon}
              title={t('rd.list.empty_custom_title')}
              description={t('rd.list.empty_custom')}
              action={
                <Button type="button" onClick={() => setDialog({ kind: 'new' })}>
                  <PlusIcon aria-hidden="true" />
                  {t('rd.new_type')}
                </Button>
              }
            />
          ) : null}
          {shown.length === 0 ? (
            all.length === 0 ? (
              <EmptyState icon={ListChecksIcon} title={t('types.emptyTitle')} description={t('types.empty')} />
            ) : (
              <p className="py-6 text-center text-sm text-muted-foreground">{t('rd.list.no_match')}</p>
            )
          ) : narrow ? (
            <ul aria-label={t('types.caption')} className="flex flex-col gap-3">
              {shown.map((type) => (
                <li key={type.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
                  <div className="flex items-start justify-between gap-2">
                    <Link href={APPROVALS_PATHS.type(type.id)} className="font-medium text-primary underline-offset-4 hover:underline">
                      {pick(type.name_ar, type.name_en)}
                    </Link>
                    {menu(type)}
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <TypeStatusBadge status={typeStatus(type)} />
                    {flag(type)}
                  </div>
                  <p className="text-sm text-muted-foreground">{audience(type.audience)}</p>
                  <p className="text-xs text-muted-foreground">
                    {t('rd.list.counts', { fields: type.fields_count, chains: type.chains_count })}
                  </p>
                </li>
              ))}
            </ul>
          ) : (
            <TableRegion label={t('types.caption')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('types.caption')}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('types.col.type')}</th>
                    <th scope="col" className={thClasses}>{t('rd.list.source')}</th>
                    <th scope="col" className={thClasses}>{t('rd.list.status')}</th>
                    <th scope="col" className={thClasses}>{t('rd.list.who')}</th>
                    <th scope="col" className={thClasses}>{t('rd.list.fields')}</th>
                    <th scope="col" className={thClasses}>{t('rd.list.chains')}</th>
                    <th scope="col" className={thClasses}>
                      <span className="sr-only">{t('types.col.actions')}</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {shown.map((type) => (
                    <tr key={type.id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        <Link href={APPROVALS_PATHS.type(type.id)} className="text-primary underline-offset-4 hover:underline">
                          {pick(type.name_ar, type.name_en)}
                        </Link>
                      </th>
                      <td className={tdClasses}>{source(type)}</td>
                      <td className={tdClasses}>
                        <div className="flex flex-wrap gap-1">
                          <TypeStatusBadge status={typeStatus(type)} />
                          {flag(type)}
                        </div>
                      </td>
                      <td className={tdClasses}>{audience(type.audience)}</td>
                      <td className={`${tdClasses} tabular-nums`}>{type.fields_count}</td>
                      <td className={`${tdClasses} tabular-nums`}>{type.chains_count}</td>
                      <td className={tdClasses}>{menu(type)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
        </>
      )}
      {dialog?.kind === 'new' ? (
        <NewTypeDialog
          types={all}
          copyFrom={dialog.copyFrom ?? null}
          onClose={() => setDialog(null)}
          onCreated={(type) => {
            setDialog(null);
            navigate(APPROVALS_PATHS.type(type.id, 'form'));
          }}
        />
      ) : null}
      {dialog?.kind === 'toggle' ? (
        <ToggleDialog
          type={dialog.type}
          onClose={() => setDialog(null)}
          onDone={(type) => {
            setDialog(null);
            replace(type);
            setNotice(type.enabled ? t('rd.list.reactivated') : t('rd.list.stopped'));
          }}
        />
      ) : null}
      {dialog?.kind === 'delete' ? (
        <DeleteDraftDialog
          type={dialog.type}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            setNotice(t('rd.list.deleted'));
            if (state.status === 'ready') setData({ ...state.data, items: state.data.items.filter((item) => item.id !== dialog.type.id) });
          }}
        />
      ) : null}
      {dialog?.kind === 'preview' ? <PreviewDialog type={dialog.type} version="published" onClose={() => setDialog(null)} /> : null}
    </>
  );
}

/** Stop (no new submissions; open requests continue) or reactivate a type. */
export function ToggleDialog({ type, onClose, onDone }: { type: RequestType; onClose: () => void; onDone: (type: RequestType) => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const stopping = type.enabled;
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      approvalsApi.updateRequestType(client, type.id, {
        name_ar: type.name_ar,
        name_en: type.name_en,
        submit_mode: type.submit_mode,
        enabled: !type.enabled,
      }),
    );
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={stopping ? t('rd.list.stop_title', { name: pick(type.name_ar, type.name_en) }) : t('rd.list.reactivate_title', { name: pick(type.name_ar, type.name_en) })}
      description={stopping ? t('rd.list.stop_confirm') : t('rd.list.reactivate_confirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={stopping ? t('rd.list.stop') : t('rd.list.reactivate')}
      submitVariant={stopping ? 'destructive' : 'default'}
    />
  );
}

/** Deletes a company draft that was never published (with its draft form and paths). */
export function DeleteDraftDialog({ type, onClose, onDone }: { type: RequestType; onClose: () => void; onDone: () => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(async () => {
      const result = await approvalsApi.deleteRequestType(client, type.id);
      return { ...result, data: result.response.ok ? true : undefined };
    });
    setSaving(false);
    if (outcome.ok) onDone();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={`${t('rd.delete_draft')}: ${pick(type.name_ar, type.name_en)}`}
      description={t('rd.delete_confirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('rd.delete_draft')}
      submitVariant="destructive"
    />
  );
}
