import type { Schemas } from '@datropix/api-client';
import { EllipsisVerticalIcon, PlusIcon } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { AssignRoleDialog } from './AssignRoleDialog';
import { UnassignDialog } from './RoleDialogs';
import { BackLink } from './RolePage';
import { EventTable } from './RoleLogTab';
import { loadAllMembers, rolesApi } from './rolesApi';
import { type EffectivePermission, type Member, type RoleAssignment, type RoleView, reachMode } from './rolesModel';
import {
  PermissionName,
  catalogMap,
  groupOfCode,
  sortGroups,
  useAssignmentText,
  useEffectiveText,
  useGroupLabel,
  useMemberLabel,
  useMyMembershipId,
  useOrgNames,
  usePermissionLabel,
  useReachLabel,
  useRoleName,
} from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

type AuditEvent = Schemas['AuditEventView'];

/** `/me/access` — the signed-in user's own permissions, read-only (spec 06 D4). */
export function MyAccessPage() {
  const me = useMyMembershipId();
  if (!me) return <LoadingState lines={6} />;
  return <UserAccessPage membershipId={me} self />;
}

/**
 * `/admin/users/<membership_id>/access` — what one user can really do and why (spec 06 §4): his roles
 * with their assignment reach (change / remove / add), the effective permissions as computed by the
 * SERVER with «لماذا؟» per permission, and the change history of his current assignments.
 */
export function UserAccessPage({ membershipId, self = false }: { membershipId: string; self?: boolean }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const memberLabel = useMemberLabel();
  const roleName = useRoleName();
  const formatters = useDateFormatters();
  const names = useOrgNames();
  const assignmentText = useAssignmentText(names);
  const effective = useApiLoad(() => rolesApi.effective(client, membershipId), [client, membershipId]);
  const rolesLoad = useApiLoad(() => rolesApi.roles(client), [client]);
  const catalogLoad = useApiLoad(() => rolesApi.permissions(client), [client]);
  const [members, setMembers] = useState<LoadState<Member[]>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [dialog, setDialog] = useState<{ kind: 'add' } | { kind: 'change' | 'remove'; assignment: RoleAssignment } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    setMembers({ status: 'loading' });
    void loadAllMembers(client).then((outcome) => {
      if (active) setMembers(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
    });
    return () => {
      active = false;
    };
  }, [client, attempt]);

  const roles = rolesLoad.state.status === 'ready' ? rolesLoad.state.data.roles : null;
  const catalog = catalogLoad.state.status === 'ready' ? catalogLoad.state.data.permissions : null;
  const byCode = useMemo(() => catalogMap(catalog), [catalog]);
  const member = members.status === 'ready' ? members.data.find((candidate) => candidate.membership_id === membershipId) : undefined;
  const canAssign = !self && permissions.can(PERMISSION.roleAssign);
  const canAudit = !self && permissions.can(PERMISSION.auditRead);
  const user = memberLabel(membershipId, member?.employee);
  const title = self ? t('access.titleSelf') : t('access.titleOf', { user });

  function changed(message: string) {
    setDialog(null);
    setNotice(message);
    setAttempt((n) => n + 1);
    effective.reload();
  }

  if (effective.state.status === 'loading') return <LoadingState lines={8} />;
  if (effective.state.status === 'failed') {
    const failure = effective.state.failure;
    return (
      <>
        {self ? null : <BackLink />}
        <PageHeader title={title} />
        {failure.kind === 'denied' ? (
          <DeniedState description={t('access.denied')} />
        ) : failure.code === 'NOT_FOUND' ? (
          <InlineMessage tone="warning">{t('access.notFound')}</InlineMessage>
        ) : (
          <ApiFailureState failure={failure} onRetry={effective.reload} />
        )}
      </>
    );
  }
  const items = effective.state.data.items;

  // Roles: from the users list when readable; otherwise (self view without `platform.user.read`) from
  // the "why" lines of the effective permissions, which name every role that gives something.
  const assignments: Array<Pick<RoleAssignment, 'role_code' | 'scope' | 'legal_entity_id' | 'org_unit_id'> & Partial<RoleAssignment>> =
    member?.roles ??
    [...new Map(items.flatMap((item) => item.via).map((via) => [via.role_code, via])).values()].map((via) => ({
      role_code: via.role_code,
      scope: via.assignment_scope,
      legal_entity_id: via.legal_entity_id,
      org_unit_id: via.org_unit_id,
    }));
  const roleOf = (code: string): RoleView | undefined => roles?.find((role) => role.code === code);

  return (
    <>
      {self ? null : <BackLink />}
      <PageHeader
        title={title}
        subtitle={self ? t('access.selfNote') : undefined}
        actions={
          canAssign ? (
            <Button type="button" onClick={() => setDialog({ kind: 'add' })}>
              <PlusIcon aria-hidden="true" />
              {t('access.addRole')}
            </Button>
          ) : null
        }
      />
      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success" className="mb-4">{notice}</InlineMessage> : null}
      </div>

      <section aria-labelledby="access-roles" className="mb-8 flex flex-col gap-3">
        <h2 id="access-roles" className="text-lg font-semibold">
          {t('access.roles')}
        </h2>
        {assignments.length === 0 ? (
          <p className="text-sm text-muted-foreground">{self ? t('access.noneSelf') : t('access.none')}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {assignments.map((assignment) => {
              const role = roleOf(assignment.role_code);
              const name = role ? roleName(role) : assignment.role_code;
              return (
                <li key={assignment.role_code} className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-card border border-border bg-card p-3">
                  <span className="min-w-0 flex-1 font-medium">
                    {permissions.can(PERMISSION.roleRead) && !self ? (
                      <Link href={`/admin/roles/${encodeURIComponent(assignment.role_code)}`} className="text-primary underline-offset-4 hover:underline">
                        {name}
                      </Link>
                    ) : (
                      name
                    )}
                    {role && !role.is_system ? <span className="text-sm font-normal text-muted-foreground"> ({t('type.custom')})</span> : null}
                  </span>
                  <span className="text-sm">{t('access.reachOf', { reach: assignmentText(assignment) })}</span>
                  {assignment.created_at ? (
                    <span className="text-sm text-muted-foreground">
                      {t('access.since', { date: formatters.instant(assignment.created_at) })}
                    </span>
                  ) : null}
                  {canAssign && assignment.id ? (
                    <DropdownMenu>
                      <DropdownMenuTrigger asChild>
                        <Button type="button" variant="ghost" size="icon" aria-label={t('users.rowActions', { user: name })}>
                          <EllipsisVerticalIcon aria-hidden="true" />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem onSelect={() => setDialog({ kind: 'change', assignment: assignment as RoleAssignment })}>
                          {t('users.changeReach')}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          className="text-danger-fg"
                          onSelect={() => setDialog({ kind: 'remove', assignment: assignment as RoleAssignment })}
                        >
                          {t('users.unassign')}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <EffectiveList items={items} byCode={byCode} roles={roles} self={self} names={names} />

      {canAudit && member && member.roles.length > 0 ? <AssignmentHistory assignments={member.roles} /> : null}

      {dialog?.kind === 'add' ? (
        <AssignRoleDialog
          mode="assign"
          membershipId={membershipId}
          roles={roles?.filter((role) => !assignments.some((held) => held.role_code === role.code)) ?? null}
          names={names}
          onClose={() => setDialog(null)}
          onDone={() => changed(t('assign.assigned'))}
        />
      ) : null}
      {dialog?.kind === 'change' ? (
        <AssignRoleDialog
          mode="change"
          membershipId={membershipId}
          role={roleOf(dialog.assignment.role_code)}
          existing={dialog.assignment}
          names={names}
          onClose={() => setDialog(null)}
          onDone={() => changed(t('assign.changed'))}
        />
      ) : null}
      {dialog?.kind === 'remove' ? (
        <UnassignDialog
          membershipId={membershipId}
          userLabel={user}
          role={roleOf(dialog.assignment.role_code) ?? { code: dialog.assignment.role_code, name_ar: dialog.assignment.role_code, name_en: dialog.assignment.role_code }}
          onClose={() => setDialog(null)}
          onDone={() => changed(t('users.removed', { user }))}
        />
      ) : null}
    </>
  );
}

/** «ما يستطيع فعله فعلياً»: grouped by module, the server's reach text, and «لماذا؟» per permission. */
function EffectiveList({
  items,
  byCode,
  roles,
  self,
  names,
}: {
  items: readonly EffectivePermission[];
  byCode: ReadonlyMap<string, Schemas['PermissionView']> | null;
  roles: readonly RoleView[] | null;
  self: boolean;
  names: ReturnType<typeof useOrgNames>;
}) {
  const { t } = useRolesTranslation();
  const label = usePermissionLabel();
  const groupLabel = useGroupLabel();
  const effectiveText = useEffectiveText(names);
  const assignmentText = useAssignmentText(names);
  const reachLabel = useReachLabel();
  const roleName = useRoleName();
  const [query, setQuery] = useState('');
  const [module, setModule] = useState('');
  const [why, setWhy] = useState<string | null>(null);

  const groupOf = (code: string) => byCode?.get(code)?.group ?? groupOfCode(code);
  const groups = sortGroups(new Set(items.map((item) => groupOf(item.code))));
  const needle = query.trim().toLocaleLowerCase();
  const shown = items.filter(
    (item) =>
      (!module || groupOf(item.code) === module) &&
      (!needle || item.code.includes(needle) || label(item.code).toLocaleLowerCase().includes(needle)),
  );

  function reachText(item: EffectivePermission): string {
    const mode = reachMode({ code: item.code, scoped: item.scoped });
    if (mode === 'self') return t('reach.ownOnly');
    if (mode === 'flat') return t('reach.flat');
    const text = item.scopes.map(effectiveText).join(' + ');
    return mode === 'notYet' ? `${text} — ${t('reach.notYet')}` : text;
  }

  return (
    <section aria-labelledby="access-effective" className="mb-8 flex flex-col gap-3">
      <h2 id="access-effective" className="text-lg font-semibold">
        {self ? t('access.effectiveSelf') : t('access.effective')}
      </h2>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('access.search')}>
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <Field label={t('access.module')}>
          {(control) => (
            <Select {...control} value={module} onChange={(event) => setModule(event.target.value)}>
              <option value="">{t('access.moduleAll')}</option>
              {groups.map((group) => (
                <option key={group} value={group}>
                  {groupLabel(group)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {shown.length === 0 ? <p className="text-sm text-muted-foreground">{t('access.noEffective')}</p> : null}
      {groups
        .filter((group) => shown.some((item) => groupOf(item.code) === group))
        .map((group) => (
          <div key={group} className="rounded-card border border-border bg-card">
            <h3 className="border-b border-border px-4 py-2 font-semibold">{groupLabel(group)}</h3>
            <ul>
              {shown
                .filter((item) => groupOf(item.code) === group)
                .map((item) => {
                  const open = why === item.code;
                  return (
                    <li key={item.code} className="flex flex-col gap-1 border-b border-border px-4 py-3 last:border-b-0">
                      {/* Phone: reach text on its own line under the label (spec 06 §4 mobile). */}
                      <div className="flex flex-col gap-1 sm:flex-row sm:items-center sm:gap-4">
                        <span className="min-w-0 flex-1 text-sm font-medium">
                          <PermissionName code={item.code} catalog={byCode} />
                        </span>
                        <span className="text-sm text-muted-foreground sm:w-80">{reachText(item)}</span>
                        <Button
                          type="button"
                          size="sm"
                          variant="ghost"
                          aria-expanded={open}
                          aria-controls={`why-${item.code}`}
                          aria-label={t('access.whyOf', { permission: label(item.code) })}
                          onClick={() => setWhy(open ? null : item.code)}
                        >
                          {t('access.why')}
                        </Button>
                      </div>
                      {open ? (
                        <ul id={`why-${item.code}`} className="flex list-disc flex-col gap-1 ps-5 text-sm">
                          {item.via.map((via) => {
                            const role = roles?.find((candidate) => candidate.code === via.role_code);
                            const values = {
                              role: role ? roleName(role) : via.role_code,
                              grant: reachLabel(via.grant_reach),
                              assignment: assignmentText({
                                scope: via.assignment_scope,
                                legal_entity_id: via.legal_entity_id,
                                org_unit_id: via.org_unit_id,
                              }),
                            };
                            return <li key={via.role_code}>{via.effective ? t('access.via', values) : t('access.viaEmpty', values)}</li>;
                          })}
                        </ul>
                      ) : null}
                    </li>
                  );
                })}
            </ul>
          </div>
        ))}
    </section>
  );
}

/** «سجل التغييرات»: audit events of the user's current assignments (`membership_role` by assignment id). */
function AssignmentHistory({ assignments }: { assignments: readonly RoleAssignment[] }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const [events, setEvents] = useState<AuditEvent[] | null | undefined>();
  const ids = assignments.map((assignment) => assignment.id).join(',');

  useEffect(() => {
    let active = true;
    setEvents(undefined);
    void Promise.all(ids.split(',').map((id) => callApi(() => rolesApi.assignmentLog(client, id)))).then((outcomes) => {
      if (!active) return;
      if (outcomes.some((outcome) => !outcome.ok)) {
        setEvents(null);
        return;
      }
      const all = outcomes.flatMap((outcome) => (outcome.ok ? outcome.data.items : []));
      setEvents(all.sort((a, b) => b.occurred_at.localeCompare(a.occurred_at)));
    });
    return () => {
      active = false;
    };
  }, [client, ids]);

  return (
    <section aria-labelledby="access-log" className="flex flex-col gap-3">
      <h2 id="access-log" className="text-lg font-semibold">
        {t('access.log')}
      </h2>
      <p className="text-sm text-muted-foreground">{t('access.logNote')}</p>
      {events === undefined ? <LoadingState lines={3} /> : null}
      {events === null ? <InlineMessage tone="warning">{t('access.logFailed')}</InlineMessage> : null}
      {events && events.length === 0 ? <p className="text-sm text-muted-foreground">{t('access.logEmpty')}</p> : null}
      {events && events.length > 0 ? <EventTable events={events} catalog={null} caption={t('access.logCaption')} /> : null}
    </section>
  );
}
