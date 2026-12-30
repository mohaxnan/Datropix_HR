import { CheckIcon } from 'lucide-react';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { GroupRole, Team } from './teamModel';

/** The name of a role; its code where a newer server sends one this page has no word for. */
export function useRoleName() {
  const { t } = usePayrollTranslation();
  return (role: GroupRole): string => t(`paySettings.team.role.${role}`, { defaultValue: role });
}

/** What each role may do on the runs of its group, as the server says it. */
export function RolesDialog({ roles, onClose }: { roles: Team['roles']; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const roleName = useRoleName();
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{t('paySettings.team.aboutRoles')}</DialogTitle>
        <DialogDescription>{t('paySettings.team.rolesAbout')}</DialogDescription>
        <div className="flex flex-col gap-3">
          {roles.map(({ role, rights }) => (
            <section key={role} aria-labelledby={`pay-group-role-${role}`} className="rounded-card border border-border px-4 py-3">
              <h3 id={`pay-group-role-${role}`} className="text-sm font-semibold">
                {roleName(role)}
              </h3>
              <ul className="mt-1.5 flex flex-col gap-1 text-sm">
                {rights.map((right) => (
                  <li key={right} className="flex items-start gap-2">
                    <CheckIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                    {t(`paySettings.team.right.${right}`, { defaultValue: t('paySettings.team.right.other') })}
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
