import {
  BanIcon,
  CheckCheckIcon,
  CircleCheckIcon,
  CirclePauseIcon,
  ClockIcon,
  EllipsisVerticalIcon,
  MailIcon,
  TimerOffIcon,
  UserPlusIcon,
  UsersIcon,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useApiClient } from '@/lib/api';
import { type CallOutcome, type LoadState, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { companyName, currentMembership, useOptionalSession } from '@/modules/auth/session';
import { loadAllMembers, rolesApi } from '../rolesApi';
import type { Member, RoleView } from '../rolesModel';
import { Badge, Ltr, Notice, TableRegion, tdClasses, thClasses, useMemberLabel, useMyMembershipId, useRoleName } from '../rolesUi';
import { useRolesTranslation } from '../useRolesTranslation';
import { InviteActionDialog, InviteDialog, MemberStatusDialog, isolate } from './UserDialogs';
import { loadInvites } from './usersApi';
import {
  type InviteState,
  type InviteView,
  type MyGrants,
  afterCreate,
  canResend,
  canRevoke,
  myGrantsOf,
  sortInvites,
  withInvite,
} from './usersModel';

type Dialog =
  | { kind: 'invite' }
  | { kind: 'deactivate' | 'reactivate'; member: Member }
  | { kind: 'resend' | 'revoke'; invite: InviteView }
  | null;

const STATE_BADGE: Record<InviteState, { tone: 'info' | 'warning' | 'success' | 'muted'; icon: typeof ClockIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  EXPIRED: { tone: 'warning', icon: TimerOffIcon },
  ACCEPTED: { tone: 'success', icon: CheckCheckIcon },
  REVOKED: { tone: 'muted', icon: BanIcon },
};

/** Loads a list with the cursor helpers (members / invitations), with a retry. */
function useListLoad<T>(load: () => Promise<CallOutcome<T>>) {
  const [state, setState] = useState<LoadState<T>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const loadRef = useRef(load);
  useEffect(() => {
    loadRef.current = load;
  });
  useEffect(() => {
    let active = true;
    setState({ status: 'loading' });
    void loadRef.current().then((outcome) => {
      if (active) setState(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
    });
    return () => {
      active = false;
    };
  }, [attempt]);
  return { state, setState, reload: () => setAttempt((n) => n + 1) };
}

/**
 * `/admin/users` (ux/02 §2, T-0093 part 3): the company's users with their roles and status, and the
 * invitations sent by e-mail. Invite / resend / revoke / deactivate / reactivate are offered only to holders
 * of `platform.role.assign`; the server still checks every call (grant ≤ own, own membership, last owner).
 */
export function UsersPage() {
  const { t } = useRolesTranslation();
  const { i18n } = useTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const session = useOptionalSession();
  const me = useMyMembershipId();
  const memberLabel = useMemberLabel();
  const roleName = useRoleName();
  const formatters = useDateFormatters();
  const [dialog, setDialog] = useState<Dialog>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const canAssign = permissions.can(PERMISSION.roleAssign);
  const canOpenAccess = permissions.can(PERMISSION.roleRead) && permissions.can(PERMISSION.userRead);

  const members = useListLoad(() => loadAllMembers(client));
  const invites = useListLoad(() => loadInvites(client));
  const [roles, setRoles] = useState<readonly RoleView[] | null | undefined>(undefined);
  const [mine, setMine] = useState<MyGrants>(null);

  useEffect(() => {
    let active = true;
    void callApi(() => rolesApi.roles(client)).then((outcome) => {
      if (active) setRoles(outcome.ok ? outcome.data.roles : null);
    });
    return () => {
      active = false;
    };
  }, [client]);

  // Own effective permissions decide which roles the invite form offers (grant ≤ own); unknown = all but owner.
  useEffect(() => {
    if (!me || !canAssign) return;
    let active = true;
    void callApi(() => rolesApi.effective(client, me)).then((outcome) => {
      if (active) setMine(outcome.ok ? myGrantsOf(outcome.data.items) : null);
    });
    return () => {
      active = false;
    };
  }, [client, me, canAssign]);

  const company = useMemo(() => {
    const signedIn = session?.state.status === 'signed-in' ? session.state.session : null;
    const membership = signedIn ? currentMembership(signedIn) : undefined;
    return membership ? companyName(membership, currentLocale(i18n)) : t('members.thisCompany');
  }, [session, i18n, t]);

  const roleLabel = (code: string) => {
    const role = roles?.find((candidate) => candidate.code === code);
    return role ? roleName(role) : code;
  };

  const header = (
    <PageHeader
      title={t('members.title')}
      subtitle={t('members.subtitle')}
      actions={
        canAssign ? (
          <Button type="button" onClick={() => setDialog({ kind: 'invite' })}>
            <UserPlusIcon aria-hidden="true" />
            {t('members.inviteAction')}
          </Button>
        ) : null
      }
    />
  );

  if (members.state.status === 'failed' && members.state.failure.kind === 'denied') {
    return (
      <>
        {header}
        <ApiFailureState failure={members.state.failure} />
      </>
    );
  }

  function changed(message: string) {
    setDialog(null);
    setNotice(message);
  }

  function setMemberStatus(membershipId: string, status: Member['status']) {
    if (members.state.status !== 'ready') return;
    members.setState({
      status: 'ready',
      data: members.state.data.map((member) => (member.membership_id === membershipId ? { ...member, status } : member)),
    });
  }

  function setInvites(next: (current: InviteView[]) => InviteView[]) {
    if (invites.state.status !== 'ready') {
      invites.reload();
      return;
    }
    invites.setState({ status: 'ready', data: next(invites.state.data) });
  }

  const memberActions = (member: Member) => {
    const own = member.membership_id === me;
    return {
      access: canOpenAccess,
      status: canAssign && !own ? (member.status === 'ACTIVE' ? ('deactivate' as const) : ('reactivate' as const)) : null,
    };
  };

  return (
    <>
      {header}
      <Notice text={notice} />
      {!canAssign ? <p className="mb-4 text-sm text-muted-foreground">{t('members.readOnly')}</p> : null}

      <section aria-labelledby="members-heading" className="mb-8 flex flex-col gap-3">
        <h2 id="members-heading" className="text-lg font-semibold">
          {t('members.listTitle')}
        </h2>
        {members.state.status === 'loading' ? <LoadingState lines={6} label={t('members.loading')} /> : null}
        {members.state.status === 'failed' ? (
          <ApiFailureState failure={members.state.failure} onRetry={members.reload} headingLevel={3} />
        ) : null}
        {members.state.status === 'ready' && members.state.data.every((member) => member.membership_id === me) ? (
          <EmptyState
            icon={UsersIcon}
            headingLevel={3}
            title={t('members.empty')}
            action={
              canAssign ? (
                <Button type="button" onClick={() => setDialog({ kind: 'invite' })}>
                  {t('members.inviteAction')}
                </Button>
              ) : undefined
            }
          />
        ) : null}
        {members.state.status === 'ready' && members.state.data.some((member) => member.membership_id !== me) ? (
          <TableRegion label={t('members.listTitle')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('members.listTitle')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>
                    {t('members.col.user')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('members.col.roles')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('members.col.status')}
                  </th>
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('members.col.actions')}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {members.state.data.map((member) => {
                  const user = memberLabel(member.membership_id, member.employee);
                  const actions = memberActions(member);
                  return (
                    <tr key={member.membership_id} className="border-t border-border">
                      <td className={tdClasses}>
                        {actions.access ? (
                          <Link
                            href={`/admin/users/${member.membership_id}/access`}
                            className="text-primary underline-offset-4 hover:underline"
                          >
                            {user}
                          </Link>
                        ) : (
                          user
                        )}
                      </td>
                      <td className={tdClasses}>
                        {member.roles.length > 0 ? member.roles.map((role) => roleLabel(role.role_code)).join(t('members.separator')) : t('members.noRoles')}
                      </td>
                      <td className={tdClasses}>
                        {member.status === 'ACTIVE' ? (
                          <Badge tone="success" icon={CircleCheckIcon}>
                            {t('members.status.ACTIVE')}
                          </Badge>
                        ) : (
                          <div className="flex flex-col gap-1">
                            <Badge tone="muted" icon={CirclePauseIcon}>
                              {t('members.status.SUSPENDED')}
                            </Badge>
                            <span className="text-xs text-muted-foreground">{t('members.suspendedHint', { company: isolate(company) })}</span>
                          </div>
                        )}
                      </td>
                      <td className={`${tdClasses} text-end`}>
                        {actions.access || actions.status ? (
                          <DropdownMenu>
                            <DropdownMenuTrigger asChild>
                              <Button type="button" variant="ghost" size="icon" aria-label={t('members.rowActions', { user })}>
                                <EllipsisVerticalIcon aria-hidden="true" />
                              </Button>
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end">
                              {actions.access ? (
                                <DropdownMenuItem onSelect={() => navigate(`/admin/users/${member.membership_id}/access`)}>
                                  {t('members.openAccess')}
                                </DropdownMenuItem>
                              ) : null}
                              {actions.status ? (
                                <DropdownMenuItem
                                  className={actions.status === 'deactivate' ? 'text-danger-fg' : undefined}
                                  onSelect={() => setDialog({ kind: actions.status!, member })}
                                >
                                  {t(`members.${actions.status}.action`)}
                                </DropdownMenuItem>
                              ) : null}
                            </DropdownMenuContent>
                          </DropdownMenu>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
        ) : null}
        {members.state.status === 'ready' && canAssign ? (
          <p className="text-xs text-muted-foreground">{t('members.selfNote')}</p>
        ) : null}
      </section>

      <section aria-labelledby="invites-heading" className="flex flex-col gap-3">
        <h2 id="invites-heading" className="text-lg font-semibold">
          {t('members.invites.title')}
        </h2>
        {invites.state.status === 'loading' ? <LoadingState lines={3} label={t('members.invites.loading')} /> : null}
        {invites.state.status === 'failed' ? (
          <ApiFailureState failure={invites.state.failure} onRetry={invites.reload} headingLevel={3} />
        ) : null}
        {invites.state.status === 'ready' && invites.state.data.length === 0 ? (
          <EmptyState icon={MailIcon} headingLevel={3} title={t('members.invites.empty')} />
        ) : null}
        {invites.state.status === 'ready' && invites.state.data.length > 0 ? (
          <TableRegion label={t('members.invites.title')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('members.invites.title')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>
                    {t('members.invites.col.email')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('members.invites.col.roles')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('members.invites.col.state')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('members.invites.col.sent')}
                  </th>
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('members.col.actions')}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {sortInvites(invites.state.data).map((invite) => {
                  const badge = STATE_BADGE[invite.state];
                  const when =
                    invite.state === 'ACCEPTED'
                      ? invite.accepted_at
                      : invite.state === 'REVOKED'
                        ? invite.revoked_at
                        : invite.expires_at;
                  const offered = canAssign ? { resend: canResend(invite), revoke: canRevoke(invite) } : { resend: false, revoke: false };
                  const sender = invite.invited_by_membership_id
                    ? memberLabel(
                        invite.invited_by_membership_id,
                        members.state.status === 'ready'
                          ? members.state.data.find((candidate) => candidate.membership_id === invite.invited_by_membership_id)?.employee
                          : null,
                      )
                    : null;
                  return (
                    <tr key={invite.id} className="border-t border-border">
                      <td className={tdClasses}>
                        <Ltr className="break-all font-sans text-sm">{invite.email}</Ltr>
                      </td>
                      <td className={tdClasses}>{invite.role_codes.map(roleLabel).join(t('members.separator'))}</td>
                      <td className={tdClasses}>
                        <div className="flex flex-col gap-1">
                          <Badge tone={badge.tone} icon={badge.icon}>
                            {t(`members.invites.state.${invite.state}`)}
                          </Badge>
                          {when ? (
                            <span className="text-xs text-muted-foreground">
                              {t(`members.invites.when.${invite.state}`, { time: formatters.instant(when) })}
                            </span>
                          ) : null}
                        </div>
                      </td>
                      <td className={tdClasses}>
                        <div className="flex flex-col gap-1">
                          <time dateTime={invite.created_at}>{formatters.instant(invite.created_at)}</time>
                          {sender ? <span className="text-xs text-muted-foreground">{t('members.invites.by', { user: sender })}</span> : null}
                        </div>
                      </td>
                      <td className={`${tdClasses} text-end`}>
                        {offered.resend || offered.revoke ? (
                          <DropdownMenu>
                            <DropdownMenuTrigger asChild>
                              <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                aria-label={t('members.invites.rowActions', { email: isolate(invite.email) })}
                              >
                                <EllipsisVerticalIcon aria-hidden="true" />
                              </Button>
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end">
                              {offered.resend ? (
                                <DropdownMenuItem onSelect={() => setDialog({ kind: 'resend', invite })}>
                                  {t('members.resend.action')}
                                </DropdownMenuItem>
                              ) : null}
                              {offered.revoke ? (
                                <DropdownMenuItem className="text-danger-fg" onSelect={() => setDialog({ kind: 'revoke', invite })}>
                                  {t('members.revoke.action')}
                                </DropdownMenuItem>
                              ) : null}
                            </DropdownMenuContent>
                          </DropdownMenu>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
        ) : null}
      </section>

      {dialog?.kind === 'invite' ? (
        <InviteDialog
          roles={roles}
          mine={mine}
          onClose={() => setDialog(null)}
          onDone={(created) => {
            setInvites((current) => afterCreate(current, created));
            changed(t('members.invite.sent', { email: isolate(created.email) }));
          }}
        />
      ) : null}
      {dialog?.kind === 'deactivate' || dialog?.kind === 'reactivate' ? (
        <MemberStatusDialog
          action={dialog.kind}
          membershipId={dialog.member.membership_id}
          userLabel={memberLabel(dialog.member.membership_id, dialog.member.employee)}
          company={company}
          onClose={() => setDialog(null)}
          onDone={() => {
            const user = memberLabel(dialog.member.membership_id, dialog.member.employee);
            setMemberStatus(dialog.member.membership_id, dialog.kind === 'deactivate' ? 'SUSPENDED' : 'ACTIVE');
            changed(t(`members.${dialog.kind}.done`, { user: isolate(user) }));
          }}
        />
      ) : null}
      {dialog?.kind === 'resend' || dialog?.kind === 'revoke' ? (
        <InviteActionDialog
          action={dialog.kind}
          invite={dialog.invite}
          onClose={() => setDialog(null)}
          onDone={(result) => {
            const email = isolate(dialog.invite.email);
            setInvites((current) => withInvite(current, result, dialog.kind === 'resend' ? dialog.invite.id : undefined));
            changed(t(`members.${dialog.kind}.done`, { email }));
          }}
        />
      ) : null}
    </>
  );
}
