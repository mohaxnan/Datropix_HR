import { ListChecksIcon, PencilIcon, PlusIcon, RefreshCwIcon, Trash2Icon, TriangleAlertIcon, UsersIcon, UsersRoundIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isStaleVersion } from '../job/jobForm';
import { PEOPLE_PATHS } from '../paths';
import { Badge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { isInUse } from './groupModel';
import { type GroupSummary, groupsApi } from './groupsApi';
import { GroupUsesList } from './groupUi';

/** `/people/groups` — employee groups (T-0172): defined once, used wherever a rule asks "who". */
export function GroupsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang } = useBilingual();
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
        <ul aria-label={t('groups.title')} className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {state.data.items.map((group) => {
            const name = pick(group.name_ar, group.name_en);
            return (
              <li key={group.id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex min-w-0 flex-col gap-0.5">
                    <h2 className="text-base font-semibold">
                      <Link href={PEOPLE_PATHS.group(group.id)} className="underline-offset-4 hover:underline">
                        {name}
                      </Link>
                    </h2>
                    <bdi lang={otherLang} className="self-start text-xs text-muted-foreground">
                      {other(group.name_ar, group.name_en)}
                    </bdi>
                  </div>
                  <Badge tone="info" icon={group.kind === 'DYNAMIC' ? RefreshCwIcon : ListChecksIcon}>
                    {t(`groups.kind.${group.kind}`)}
                  </Badge>
                </div>
                {group.description ? <p className="text-sm text-muted-foreground">{group.description}</p> : null}
                <p className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                  {group.member_count === 0 ? (
                    <Badge tone="warning" icon={TriangleAlertIcon}>
                      {t('groups.nobody')}
                    </Badge>
                  ) : group.member_count === null ? null : (
                    <span className="inline-flex items-center gap-1">
                      <UsersIcon className="size-4" aria-hidden="true" />
                      {t('groups.memberCount', { n: group.member_count })}
                    </span>
                  )}
                  <span className="text-muted-foreground">
                    {group.manager ? t('groups.managerIs', { name: pick(group.manager.full_name_ar, group.manager.full_name_en) }) : t('groups.noManager')}
                  </span>
                </p>
                {mayWrite ? (
                  <div className="flex flex-wrap gap-1">
                    <Button asChild variant="ghost" size="sm">
                      <Link href={PEOPLE_PATHS.group(group.id)}>
                        <PencilIcon aria-hidden="true" />
                        {t('common.edit')} <span className="sr-only">{name}</span>
                      </Link>
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setDeleting(group)}>
                      <Trash2Icon aria-hidden="true" />
                      {t('groups.delete.action')} <span className="sr-only">{name}</span>
                    </Button>
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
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
