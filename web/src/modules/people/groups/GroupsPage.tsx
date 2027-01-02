import { EllipsisVerticalIcon, ListChecksIcon, PencilIcon, PlusIcon, RefreshCwIcon, SearchXIcon, Trash2Icon, TriangleAlertIcon, UsersRoundIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { InfoMark } from '@/components/ui/info-mark';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isStaleVersion } from '../job/jobForm';
import { PEOPLE_PATHS } from '../paths';
import { Badge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { GROUP_ORDERS, type GroupOrder, isInUse, listedGroups, countUses } from './groupModel';
import { type GroupSummary, groupsApi } from './groupsApi';
import { GroupUsesList } from './groupUi';

/** `/people/groups` — employee groups (T-0172): defined once, used wherever a rule asks "who". */
export function GroupsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const search = useLocationSearch();
  const { state, reload } = useApiLoad(() => groupsApi.list(client), [client]);
  const [deleting, setDeleting] = useState<GroupSummary | null>(null);
  const [notice, setNotice] = useState<string | null>(() => (new URLSearchParams(search).get('saved') ? t('groups.saved') : null));
  const mayWrite = can(PERMISSION.employeeWrite);
  const add = (
    <Button asChild>
      <Link href={PEOPLE_PATHS.newGroup}>
        <PlusIcon aria-hidden="true" />
        {t('groups.add')}
      </Link>
    </Button>
  );
  const empty = state.status === 'ready' && state.data.items.length === 0;
  return (
    <>
      <PageHeader title={t('groups.title')} subtitle={t('groups.subtitle')} actions={mayWrite && state.status === 'ready' && !empty ? add : null} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : empty ? (
        <EmptyState icon={UsersRoundIcon} title={t('groups.emptyTitle')} description={t('groups.empty')} action={mayWrite ? add : null} />
      ) : (
        <GroupsTable groups={state.data.items} mayWrite={mayWrite} onDelete={setDeleting} />
      )}
      {deleting ? (
        <DeleteGroupDialog
          group={deleting}
          onClose={() => setDeleting(null)}
          onDeleted={() => {
            setDeleting(null);
            setNotice(t('groups.delete.done'));
            reload();
          }}
          onStale={() => {
            setDeleting(null);
            setNotice(null);
            reload();
          }}
        />
      ) : null}
    </>
  );
}

/** The uses of this many groups are read with the list; the others when asked (one call per group: the list has none). */
const USES_READ = 30;

/** The groups as a table (on a phone one block each), with a search, an order and the count of what is shown. */
function GroupsTable({ groups, mayWrite, onDelete }: { groups: readonly GroupSummary[]; mayWrite: boolean; onDelete: (group: GroupSummary) => void }) {
  const { t } = usePeopleTranslation();
  const { pick, other, otherLang, locale } = useBilingual();
  const [query, setQuery] = useState('');
  const [order, setOrder] = useState<GroupOrder>('NAME');
  const shown = listedGroups(groups, { query, order, locale });
  const readAtOnce = new Set(groups.slice(0, USES_READ).map((group) => group.id));
  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <Field className="sm:col-span-2" label={t('groups.list.search')}>
          {(control) => <Input {...control} type="search" name="q" autoComplete="off" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <Field label={t('groups.list.order')}>
          {(control) => (
            <Select {...control} name="order" value={order} onChange={(event) => setOrder(event.target.value as GroupOrder)}>
              {GROUP_ORDERS.map((value) => (
                <option key={value} value={value}>
                  {t(`groups.list.orderBy.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {shown.length === 0 ? (
        <EmptyState icon={SearchXIcon} title={t('groups.list.noneTitle')} description={t('groups.list.none')} />
      ) : (
        <div className="overflow-hidden rounded-card border border-border bg-card">
          <div aria-hidden="true" className="hidden bg-muted px-4 py-3 text-sm font-medium text-muted-foreground md:grid md:grid-cols-12 md:gap-4">
            <span className="col-span-4">{t('groups.list.col.name')}</span>
            <span className="col-span-2">{t('groups.list.col.members')}</span>
            <span className="col-span-2">{t('groups.list.col.manager')}</span>
            <span className="col-span-3">{t('groups.list.col.uses')}</span>
          </div>
          <ul aria-label={t('groups.title')} className="divide-y divide-border">
            {shown.map((group) => {
              const name = pick(group.name_ar, group.name_en);
              return (
                <li key={group.id} aria-label={name} className="grid grid-cols-12 gap-x-3 gap-y-2 px-4 py-3 text-sm md:items-center md:gap-4">
                  <div className="col-span-10 flex min-w-0 flex-col items-start gap-1 md:col-span-4">
                    <h2 className="text-sm font-semibold">
                      <Link href={PEOPLE_PATHS.group(group.id)} className="underline-offset-4 hover:underline">
                        {name}
                      </Link>
                    </h2>
                    <bdi lang={otherLang} className="text-xs text-muted-foreground">
                      {other(group.name_ar, group.name_en)}
                    </bdi>
                    {group.description ? <p className="line-clamp-2 text-xs text-muted-foreground">{group.description}</p> : null}
                    <Badge tone="info" icon={group.kind === 'DYNAMIC' ? RefreshCwIcon : ListChecksIcon}>
                      {t(`groups.kind.${group.kind}`)}
                    </Badge>
                  </div>
                  <div className="col-span-2 justify-self-end md:order-last md:col-span-1">
                    {mayWrite ? <GroupMenu group={group} name={name} onDelete={() => onDelete(group)} /> : null}
                  </div>
                  <div className="col-span-12 md:col-span-2">
                    <span className="text-muted-foreground md:sr-only">{t('groups.list.col.members')}: </span>
                    {group.member_count === 0 ? (
                      <Badge tone="warning" icon={TriangleAlertIcon}>
                        {t('groups.nobody')}
                      </Badge>
                    ) : group.member_count === null ? (
                      <span className="text-muted-foreground">{t('groups.list.countHidden')}</span>
                    ) : (
                      <span className="tabular-nums">{group.member_count}</span>
                    )}
                  </div>
                  <div className="col-span-12 min-w-0 md:col-span-2">
                    <span className="text-muted-foreground md:sr-only">{t('groups.list.col.manager')}: </span>
                    {group.manager ? (
                      <>
                        {pick(group.manager.full_name_ar, group.manager.full_name_en)}
                        {group.extra_managers.length > 0 ? (
                          <span className="block text-xs text-muted-foreground" title={group.extra_managers.map((person) => pick(person.full_name_ar, person.full_name_en)).join(t('groups.list.separator'))}>
                            {t('groups.list.moreManagers', { count: group.extra_managers.length })}
                          </span>
                        ) : null}
                      </>
                    ) : (
                      <span className="text-muted-foreground">{t('groups.noManager')}</span>
                    )}
                  </div>
                  <div className="col-span-12 min-w-0 md:col-span-3">
                    <span className="text-muted-foreground md:sr-only">{t('groups.list.col.uses')}: </span>
                    <UsesCell id={group.id} name={name} atOnce={readAtOnce.has(group.id)} />
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      )}
      <p role="status" className="text-sm text-muted-foreground tabular-nums">
        {t('groups.list.count', { shown: shown.length, total: groups.length })}
      </p>
    </div>
  );
}

function GroupMenu({ group, name, onDelete }: { group: GroupSummary; name: string; onDelete: () => void }) {
  const { t } = usePeopleTranslation();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" size="icon" variant="ghost" aria-label={t('groups.list.actionsOf', { name })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem asChild>
          <Link href={PEOPLE_PATHS.group(group.id)}>
            <PencilIcon aria-hidden="true" />
            {t('common.edit')}
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onDelete}>
          <Trash2Icon aria-hidden="true" />
          {t('groups.delete.action')}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function UsesCell({ id, name, atOnce }: { id: string; name: string; atOnce: boolean }) {
  const { t } = usePeopleTranslation();
  const [asked, setAsked] = useState(atOnce);
  if (asked) return <Uses id={id} name={name} />;
  return (
    <Button type="button" size="sm" variant="ghost" onClick={() => setAsked(true)}>
      {t('groups.list.showUses')}
    </Button>
  );
}

/** Where one group is used: a chip with the count per kind, and a mark that lists the settings with their links. */
function Uses({ id, name }: { id: string; name: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => groupsApi.uses(client, id), [client, id]);
  if (state.status === 'loading') return <span className="text-muted-foreground">{t('groups.list.usesLoading')}</span>;
  if (state.status === 'failed') {
    return (
      <span className="inline-flex flex-wrap items-center gap-1 text-muted-foreground">
        {t('groups.list.usesFailed')}
        <Button type="button" size="sm" variant="ghost" onClick={reload}>
          {t('groups.list.usesRetry')}
        </Button>
      </span>
    );
  }
  const uses = state.data.items;
  if (uses.length === 0) return <span className="text-muted-foreground">{t('groups.list.unused')}</span>;
  return (
    <span className="flex flex-wrap items-center gap-1">
      {countUses(uses).map(({ kind, count }) => (
        <span key={kind} className="inline-flex items-center gap-1 rounded-badge border border-border bg-muted px-2 py-0.5 text-xs font-medium">
          {t(`groups.list.useKind.${kind}`)} <bdi className="tabular-nums">{count}</bdi>
        </span>
      ))}
      <InfoMark label={t('groups.list.usesOf', { name })}>
        <GroupUsesList uses={uses} />
      </InfoMark>
    </span>
  );
}

/**
 * Deleting a group: where it is used is read first. A group still named by a setting cannot go (the server
 * says 409 IN_USE too); the list says where to remove it.
 */
function DeleteGroupDialog({
  group,
  onClose,
  onDeleted,
  onStale,
}: {
  group: GroupSummary;
  onClose: () => void;
  onDeleted: () => void;
  onStale: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const uses = useApiLoad(() => groupsApi.uses(client, group.id), [client, group.id]);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [stale, setStale] = useState(false);
  const name = pick(group.name_ar, group.name_en);
  const used = uses.state.status === 'ready' && uses.state.data.items.length > 0;

  async function submit() {
    setFailure(null);
    if (used) return;
    setSaving(true);
    const outcome = await callApi(() => groupsApi.remove(client, group.id, group.version));
    setSaving(false);
    if (outcome.ok) {
      onDeleted();
      return;
    }
    if (isStaleVersion(outcome.failure.details)) {
      setStale(true);
      return;
    }
    // Named by a setting since the list was read: read the uses again and show them.
    if (isInUse(outcome.failure.details)) {
      uses.reload();
      return;
    }
    setFailure(outcome.failure);
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.cancel')}>
        <DialogTitle>{t('groups.delete.title', { name })}</DialogTitle>
        <DialogDescription>{t('groups.delete.description')}</DialogDescription>
        <div className="flex flex-col gap-4">
          {stale ? (
            <InlineMessage tone="warning" role="alert">
              {t('groups.stale')}{' '}
              <Button type="button" size="sm" variant="outline" onClick={onStale}>
                {t('groups.reloadList')}
              </Button>
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} />
          ) : null}
          {uses.state.status === 'loading' ? <LoadingState lines={2} label={t('groups.uses.loading')} /> : null}
          {uses.state.status === 'failed' ? <ApiFailureState failure={uses.state.failure} onRetry={uses.reload} /> : null}
          {used ? (
            <InlineMessage tone="warning" role="alert">
              <p className="mb-2 font-medium">{t('groups.delete.inUse')}</p>
              <GroupUsesList uses={uses.state.status === 'ready' ? uses.state.data.items : []} />
            </InlineMessage>
          ) : uses.state.status === 'ready' ? (
            <p className="text-sm">{t('groups.delete.unused')}</p>
          ) : null}
        </div>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
            {used ? t('groups.delete.close') : t('common.cancel')}
          </Button>
          {used || stale ? null : (
            <Button type="button" variant="destructive" disabled={saving || uses.state.status !== 'ready'} onClick={() => void submit()}>
              {saving ? t('groups.delete.deleting') : t('groups.delete.confirm')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
