import { ChevronLeftIcon, EllipsisVerticalIcon, FlaskConicalIcon, SettingsIcon, UserPlusIcon } from 'lucide-react';
import { DropdownMenu as Menu } from 'radix-ui';
import { useRef } from 'react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger, menuItemClasses } from '@/components/ui/dropdown-menu';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { PAYROLL_PATHS } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { GroupTasks } from './useGroupTasks';

/** The ⋮ of a group: all its runs, its people, a trial run while one may be made, its settings; each only for whom it works. */
export function GroupMenu({ group, name, month, tasks, trial, ownPage = false, className }: { group: PayGroup; name: string; month: string; tasks: GroupTasks; /** The month has no run yet, so a trial run could take it. */ trial: boolean; /** On the page of the group itself. */ ownPage?: boolean; className?: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  // A dialog opens once the menu has given the focus back to its button: that is where the focus returns to later.
  const next = useRef<(() => void) | null>(null);
  const mayPlace = can(PERMISSION.payrollRunManage) && can(PERMISSION.employeeRead) && group.active;
  const mayTry = trial && tasks.mayTry(group);
  if (ownPage && !mayPlace && !mayTry && !tasks.maySettings) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="icon" className={cn('size-8 shrink-0 max-md:size-11', className)} aria-label={t('landing.menu.label', { group: name })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="min-w-52 overflow-visible p-1.5"
        onCloseAutoFocus={() => {
          next.current?.();
          next.current = null;
        }}
      >
        {ownPage ? null : (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => navigate(PAYROLL_PATHS.groupRuns(group.id))}>
            {t('landing.menu.all')}
          </DropdownMenuItem>
        )}
        {mayPlace ? (
          <Menu.Sub>
            <Menu.SubTrigger className={cn(menuItemClasses, 'flex min-h-9 cursor-default items-center justify-between gap-2 rounded-input px-2 py-1.5 text-sm select-none max-md:min-h-11')}>
              {t('landing.menu.people')}
              <ChevronLeftIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
            </Menu.SubTrigger>
            <Menu.SubContent sideOffset={6} className="z-50 min-w-40 rounded-card border border-border bg-popover p-1.5 text-popover-foreground shadow-md">
              <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => { next.current = () => tasks.open({ what: 'place', group }); }}>
                <UserPlusIcon aria-hidden="true" />
                {t('landing.menu.place')}
              </DropdownMenuItem>
            </Menu.SubContent>
          </Menu.Sub>
        ) : null}
        {mayTry ? (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => { next.current = () => tasks.open({ what: 'trial', group, month }); }}>
            <FlaskConicalIcon aria-hidden="true" />
            {t('trial.new')}
          </DropdownMenuItem>
        ) : null}
        {tasks.maySettings ? (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => navigate(PAYROLL_PATHS.payGroups)}>
            <SettingsIcon aria-hidden="true" />
            {t('landing.menu.settings')}
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
