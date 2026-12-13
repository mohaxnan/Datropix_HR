import { EllipsisVerticalIcon, PlusIcon, UsersIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import type { LoadState } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { AssignRoleDialog } from './AssignRoleDialog';
import { UnassignDialog } from './RoleDialogs';
import { type Member, type RoleAssignment, type RoleView, holdersOf } from './rolesModel';
import { TableRegion, tdClasses, thClasses, useAssignmentText, useMemberLabel, useOrgNames } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

/** Tab «المستخدمون» (spec 06 §2.2): who holds the role, at which assignment reach, since when. */
export function RoleUsersTab({
  role,
  members,
  roles,
  onRetry,
  onChanged,
}: {
  role: RoleView;
  members: LoadState<Member[]>;
  roles: readonly RoleView[] | null;
  onRetry: () => void;
  onChanged: (message: string) => void;
}) {
  const { t } = useRolesTranslation();
  const permissions = usePermissions();
  const formatters = useDateFormatters();
  const memberLabel = useMemberLabel();
  const names = useOrgNames();
  const assignmentText = useAssignmentText(names);
  const [dialog, setDialog] = useState<
    { kind: 'assign' } | { kind: 'change'; membershipId: string; assignment: RoleAssignment } | { kind: 'remove'; membershipId: string } | null
  >(null);
  const canAssign = permissions.can(PERMISSION.roleAssign);

  if (members.status === 'loading') return <LoadingState lines={4} />;
  if (members.status === 'failed') {
    // Without `platform.user.read` the rest of the role page is still useful: say why the list is missing.
    return members.failure.kind === 'denied' ? (
      <InlineMessage>{t('users.denied')}</InlineMessage>
    ) : (
      <ApiFailureState failure={members.failure} onRetry={onRetry} />
    );
  }
  const holders = holdersOf(members.data, role.code);
  const employeeOf = (membershipId: string) =>
    members.data.find((candidate) => candidate.membership_id === membershipId)?.employee ?? null;

  return (
    <div className="flex flex-col gap-4">
      {canAssign ? (
        <div>
          <Button type="button" className="w-full sm:w-auto" onClick={() => setDialog({ kind: 'assign' })}>
            <PlusIcon aria-hidden="true" />
            {t('users.assign')}
          </Button>
        </div>
      ) : null}
      {holders.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('users.empty')} />
      ) : (
        <TableRegion label={t('users.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('users.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>
                  {t('users.colUser')}
                </th>
                <th scope="col" className={thClasses}>
                  {t('users.colReach')}
                </th>
                <th scope="col" className={thClasses}>
                  {t('users.colSince')}
                </th>
                <th scope="col" className={thClasses}>
                  {t('users.colStatus')}
                </th>
                <th scope="col" className={thClasses}>
                  <span className="sr-only">{t('users.colActions')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {holders.map(({ member, assignment }) => {
                const user = memberLabel(member.membership_id, member.employee);
                return (
                  <tr key={member.membership_id} className="border-t border-border">
                    <td className={tdClasses}>
                      <Link
                        href={`/admin/users/${member.membership_id}/access`}
                        className="text-primary underline-offset-4 hover:underline"
                      >
                        {user}
                      </Link>
                    </td>
                    <td className={tdClasses}>{assignmentText(assignment)}</td>
                    <td className={tdClasses}>
                      <time dateTime={assignment.created_at}>{formatters.instant(assignment.created_at)}</time>
                    </td>
                    <td className={tdClasses}>{member.status === 'ACTIVE' ? t('users.statusActive') : t('users.statusSuspended')}</td>
                    <td className={`${tdClasses} text-end`}>
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button type="button" variant="ghost" size="icon" aria-label={t('users.rowActions', { user })}>
                            <EllipsisVerticalIcon aria-hidden="true" />
                          </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                          <DropdownMenuItem onSelect={() => navigate(`/admin/users/${member.membership_id}/access`)}>
                            {t('users.openAccess')}
                          </DropdownMenuItem>
                          {canAssign ? (
                            <>
                              <DropdownMenuItem
                                onSelect={() => setDialog({ kind: 'change', membershipId: member.membership_id, assignment })}
                              >
                                {t('users.changeReach')}
                              </DropdownMenuItem>
                              <DropdownMenuItem
                                className="text-danger-fg"
                                onSelect={() => setDialog({ kind: 'remove', membershipId: member.membership_id })}
                              >
                                {t('users.unassign')}
                              </DropdownMenuItem>
                            </>
                          ) : null}
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}

      {dialog?.kind === 'assign' ? (
        <AssignRoleDialog
          mode="assign"
          role={role}
          members={members.data}
          roles={roles}
          names={names}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            onChanged(t('assign.assigned'));
          }}
        />
      ) : null}
      {dialog?.kind === 'change' ? (
        <AssignRoleDialog
          mode="change"
          membershipId={dialog.membershipId}
          role={role}
          existing={dialog.assignment}
          names={names}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            onChanged(t('assign.changed'));
          }}
        />
      ) : null}
      {dialog?.kind === 'remove' ? (
        <UnassignDialog
          membershipId={dialog.membershipId}
          userLabel={memberLabel(dialog.membershipId, employeeOf(dialog.membershipId))}
          role={role}
          onClose={() => setDialog(null)}
          onDone={() => {
            const user = memberLabel(dialog.membershipId, employeeOf(dialog.membershipId));
            setDialog(null);
            onChanged(t('users.removed', { user }));
          }}
        />
      ) : null}
    </div>
  );
}
