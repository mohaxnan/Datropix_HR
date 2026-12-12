import { EllipsisVerticalIcon, PencilLineIcon, UsersIcon } from 'lucide-react';
import { type KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import {
  DeleteRoleDialog,
  NewRoleDialog,
  RenameDialog,
  RestoreDefaultsDialog,
  SaveReviewDialog,
} from './RoleDialogs';
import { PermissionTree } from './PermissionTree';
import { RoleLogTab } from './RoleLogTab';
import { RoleUsersTab } from './RoleUsersTab';
import { loadAllMembers, rolesApi } from './rolesApi';
import {
  type DraftChanges,
  type GrantReach,
  type Member,
  OWNER_ROLE,
  type TreeView,
  diffGrants,
  draftOf,
  grantsOf,
  hasChanges,
  holdersOf,
} from './rolesModel';
import { Badge, Ltr, Notice, catalogMap, useRoleName } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

type Tab = 'permissions' | 'users' | 'log';
const TABS: readonly Tab[] = ['permissions', 'users', 'log'];

function initialTab(search: string): Tab {
  const tab = new URLSearchParams(search).get('tab');
  return TABS.includes(tab as Tab) ? (tab as Tab) : 'permissions';
}

function initialView(search: string): TreeView {
  return new URLSearchParams(search).get('view') === 'new' ? 'new' : 'all';
}

/**
 * `/admin/roles/<code>` — one role (spec 06 §2): header with type / changed badge / users link, the
 * permission tree with a reach per grant and a save review, the users holding it, and its history.
 * Every rule is the server's; the screen explains refusals with one sentence each.
 */
export function RolePage({ code }: { code: string }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const roleName = useRoleName();
  const search = useLocationSearch();
  const loaded = useApiLoad(() => rolesApi.role(client, code), [client, code]);
  const catalogLoad = useApiLoad(() => rolesApi.permissions(client), [client]);
  const rolesLoad = useApiLoad(() => rolesApi.roles(client), [client]);
  const [members, setMembers] = useState<LoadState<Member[]>>({ status: 'loading' });
  const [membersAttempt, setMembersAttempt] = useState(0);
  const [tab, setTab] = useState<Tab>(() => initialTab(search));
  const [draft, setDraft] = useState<Map<string, GrantReach> | null>(null);
  const [reviewing, setReviewing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveFailure, setSaveFailure] = useState<ApiFailure | null>(null);
  const [dialog, setDialog] = useState<'copy' | 'restore' | 'rename' | 'delete' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const tabRefs = useRef<Partial<Record<Tab, HTMLButtonElement | null>>>({});

  useEffect(() => {
    let active = true;
    setMembers({ status: 'loading' });
    void loadAllMembers(client).then((outcome) => {
      if (active) setMembers(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
    });
    return () => {
      active = false;
    };
  }, [client, membersAttempt]);

  const role = loaded.state.status === 'ready' ? loaded.state.data : null;
  const catalog = useMemo(
    () => (catalogLoad.state.status === 'ready' ? catalogLoad.state.data.permissions : null),
    [catalogLoad.state],
  );
  const byCode = useMemo(() => catalogMap(catalog), [catalog]);
  const canManage = permissions.can(PERMISSION.roleManage);
  const canAudit = permissions.can(PERMISSION.auditRead);
  const isOwner = role?.code === OWNER_ROLE;
  const editable = canManage && !isOwner;

  const working = draft ?? (role ? draftOf(role.grants) : new Map<string, GrantReach>());
  const changes: DraftChanges | null = role ? diffGrants(role.grants, working) : null;
  const dirty = !!changes && hasChanges(changes);

  // Unsaved-changes guard when leaving the page (browser close / reload).
  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  const visibleTabs = TABS.filter((key) => key !== 'log' || canAudit);
  const activeTab = visibleTabs.includes(tab) ? tab : 'permissions';

  const selectTab = useCallback((next: Tab) => {
    setTab(next);
    const params = new URLSearchParams(window.location.search);
    params.set('tab', next);
    navigate(`${window.location.pathname}?${params.toString()}`, { replace: true });
  }, []);

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>) {
    const index = visibleTabs.indexOf(activeTab);
    const rtl = document.documentElement.dir === 'rtl';
    const forward = event.key === (rtl ? 'ArrowLeft' : 'ArrowRight');
    const backward = event.key === (rtl ? 'ArrowRight' : 'ArrowLeft');
    if (!forward && !backward && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    const next =
      event.key === 'Home'
        ? visibleTabs[0]!
        : event.key === 'End'
          ? visibleTabs[visibleTabs.length - 1]!
          : visibleTabs[(index + (forward ? 1 : -1) + visibleTabs.length) % visibleTabs.length]!;
    selectTab(next);
    tabRefs.current[next]?.focus();
  }

  async function save(reason: string | null) {
    if (!role) return;
    setSaving(true);
    setSaveFailure(null);
    const outcome = await callApi(() =>
      rolesApi.replaceGrants(client, role.code, { grants: grantsOf(working), expected_version: role.version, reason }),
    );
    setSaving(false);
    if (!outcome.ok) {
      setSaveFailure(outcome.failure);
      return;
    }
    loaded.setData(outcome.data.role);
    setDraft(null);
    setReviewing(false);
    setNotice(t('role.saved'));
  }

  /** STALE_VERSION: drop the draft and read the latest copy (the dialog said the edits are lost). */
  function refresh() {
    setDraft(null);
    setReviewing(false);
    setSaveFailure(null);
    loaded.reload();
  }

  if (loaded.state.status === 'loading') return <LoadingState lines={8} />;
  if (loaded.state.status === 'failed') {
    return (
      <>
        <BackLink />
        <PageHeader title={t('title')} />
        {loaded.state.failure.code === 'NOT_FOUND' ? (
          <InlineMessage tone="warning">{t('role.notFound')}</InlineMessage>
        ) : (
          <ApiFailureState failure={loaded.state.failure} onRetry={loaded.reload} />
        )}
      </>
    );
  }
  if (!role) return null;

  const name = roleName(role);
  const otherName = name === role.name_ar ? role.name_en : role.name_ar;
  const holders = members.status === 'ready' ? holdersOf(members.data, role.code) : null;
  const sensitiveAdded = changes
    ? [...changes.added.map((grant) => grant.code), ...changes.reachChanged.filter((change) => change.to === 'ASSIGNED').map((change) => change.code)].some(
        (code) => byCode?.get(code)?.sensitive,
      )
    : false;
  const sensitiveWide = sensitiveAdded && !!holders?.some(({ assignment }) => assignment.scope === 'ALL');
  const description = name === role.name_ar ? role.description_ar : role.description_en;

  return (
    // Bottom padding = the sticky save bar, so it never hides a focused control (spec 06 §8.5, 2.4.11).
    <div className={dirty ? 'pb-28' : undefined}>
      <BackLink />
      <PageHeader
        title={name}
        subtitle={
          <span className="flex flex-col gap-1">
            <span>{otherName}</span>
            {description ? <span>{description}</span> : null}
            <span>
              {t('role.codeLabel')}: <Ltr>{role.code}</Ltr>
            </span>
          </span>
        }
        actions={
          canManage ? (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="outline" size="icon" aria-label={t('common.more')}>
                  <EllipsisVerticalIcon aria-hidden="true" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {!isOwner ? <DropdownMenuItem onSelect={() => setDialog('copy')}>{t('role.copy')}</DropdownMenuItem> : null}
                {role.is_system && !isOwner ? (
                  <DropdownMenuItem onSelect={() => setDialog('restore')}>{t('role.restore')}</DropdownMenuItem>
                ) : null}
                <DropdownMenuItem onSelect={() => setDialog('rename')}>{t('role.rename')}</DropdownMenuItem>
                {!role.is_system ? (
                  <DropdownMenuItem onSelect={() => setDialog('delete')} className="text-danger-fg">
                    {t('role.delete')}
                  </DropdownMenuItem>
                ) : null}
              </DropdownMenuContent>
            </DropdownMenu>
          ) : null
        }
      />
      <div className="mb-4 flex flex-wrap items-center gap-2">
        <Badge tone="muted">{role.is_system ? t('type.system') : t('type.custom')}</Badge>
        {role.customized ? (
          <Badge tone="warning" icon={PencilLineIcon}>
            {t('customized')}
          </Badge>
        ) : null}
        <Button type="button" size="sm" variant="link" onClick={() => selectTab('users')}>
          <UsersIcon aria-hidden="true" />
          {t('usersCount', { count: role.user_count })}
        </Button>
      </div>

      <Notice text={notice} />
      {isOwner ? <InlineMessage className="mb-4">{t('role.ownerReadOnly')}</InlineMessage> : null}
      {!canManage && !isOwner ? <InlineMessage className="mb-4">{t('common.readOnlyNotice')}</InlineMessage> : null}

      <div role="tablist" aria-label={t('role.tabs')} className="mb-4 flex flex-wrap gap-1 border-b border-border">
        {visibleTabs.map((key) => (
          <button
            key={key}
            ref={(element) => {
              tabRefs.current[key] = element;
            }}
            type="button"
            role="tab"
            id={`role-tab-${key}`}
            aria-selected={activeTab === key}
            aria-controls={`role-panel-${key}`}
            tabIndex={activeTab === key ? 0 : -1}
            onClick={() => selectTab(key)}
            onKeyDown={onTabKey}
            className={cn(
              '-mb-px min-h-(--control-height) border-b-2 px-4 text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring',
              activeTab === key ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
            )}
          >
            {t(`role.tab.${key}`)}
          </button>
        ))}
      </div>

      <div role="tabpanel" id={`role-panel-${activeTab}`} aria-labelledby={`role-tab-${activeTab}`}>
        {activeTab === 'permissions' ? (
          catalogLoad.state.status === 'loading' ? (
            <LoadingState lines={8} />
          ) : catalogLoad.state.status === 'failed' ? (
            <ApiFailureState failure={catalogLoad.state.failure} onRetry={catalogLoad.reload} />
          ) : catalog ? (
            <PermissionTree
              catalog={catalog}
              draft={working}
              newCodes={new Set(role.new_codes)}
              editable={editable}
              initialView={initialView(search)}
              onChange={(next) => {
                setNotice(null);
                setDraft(next);
              }}
            />
          ) : null
        ) : null}
        {activeTab === 'users' ? (
          <RoleUsersTab
            role={role}
            members={members}
            roles={rolesLoad.state.status === 'ready' ? rolesLoad.state.data.roles : null}
            onRetry={() => setMembersAttempt((n) => n + 1)}
            onChanged={(message) => {
              setNotice(message);
              setMembersAttempt((n) => n + 1);
              loaded.reload();
            }}
          />
        ) : null}
        {activeTab === 'log' ? <RoleLogTab role={role} catalog={byCode} /> : null}
      </div>

      {dirty && editable ? (
        <div className="fixed inset-x-0 bottom-0 z-30 border-t border-border bg-card px-4 py-3 shadow-lg">
          <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-3">
            <p className="min-w-0 flex-1 text-sm">{t('role.unsaved')}</p>
            <Button type="button" variant="outline" onClick={() => setDraft(null)}>
              {t('role.discard')}
            </Button>
            <Button
              type="button"
              onClick={() => {
                setSaveFailure(null);
                setReviewing(true);
              }}
            >
              {t('role.save')}
            </Button>
          </div>
        </div>
      ) : null}

      {reviewing && changes ? (
        <SaveReviewDialog
          role={role}
          changes={changes}
          catalog={byCode}
          sensitiveWide={sensitiveWide}
          saving={saving}
          failure={saveFailure}
          onClose={() => setReviewing(false)}
          onConfirm={(reason) => void save(reason)}
          onRefresh={refresh}
        />
      ) : null}
      {dialog === 'copy' ? (
        <NewRoleDialog
          roles={rolesLoad.state.status === 'ready' ? rolesLoad.state.data.roles : [role]}
          copyFrom={role}
          onClose={() => setDialog(null)}
        />
      ) : null}
      {dialog === 'rename' ? (
        <RenameDialog
          role={role}
          onClose={() => setDialog(null)}
          onSaved={(saved) => {
            loaded.setData(saved);
            setDialog(null);
            setNotice(t('role.renamed'));
          }}
        />
      ) : null}
      {dialog === 'delete' ? <DeleteRoleDialog role={role} onClose={() => setDialog(null)} /> : null}
      {dialog === 'restore' ? (
        <RestoreDefaultsDialog
          role={role}
          onClose={() => setDialog(null)}
          onDone={(restored) => {
            loaded.setData(restored);
            setDraft(null);
            setDialog(null);
            setNotice(t('role.restored'));
          }}
        />
      ) : null}
    </div>
  );
}

export function BackLink() {
  const { t } = useRolesTranslation();
  return (
    <p className="mb-2 text-sm">
      <Link href="/admin/roles" className="text-primary underline-offset-4 hover:underline">
        {t('common.back')}
      </Link>
    </p>
  );
}
