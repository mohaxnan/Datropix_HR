import { EllipsisVerticalIcon, EyeIcon, UserIcon } from 'lucide-react';
import { useRef } from 'react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * The ⋮ of a row (T-0235, T-0278 S3): his details and his file, each only when the reader may. Amounts are added in the
 * columns of the table; his payslip is in his details.
 */
export function RunRowMenu({
  employeeId,
  whoseIds,
  onOpen,
}: {
  employeeId: string;
  /** The ids of the elements in the row that show whose row it is (his name, his employee number). */
  whoseIds: string;
  onOpen: () => void;
}) {
  const { t } = usePayrollTranslation();
  const permissions = usePermissions();
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef(false);
  return (
    <DropdownMenu>
      {/* Name and number are the button's description, not its label: a screen reader tells the rows' menus apart (also
          for a reader who sees no names), and the name stays the label of one button only, the one that opens his pay. */}
      <DropdownMenuTrigger asChild>
        <Button ref={trigger} type="button" variant="ghost" size="icon" className="size-8 shrink-0" aria-label={t('rowMenu.label')} aria-describedby={whoseIds}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        // The details open once the menu is gone: they give the focus back to its button, not to a menu item that is no more.
        onCloseAutoFocus={(event) => {
          if (!chosen.current) return;
          chosen.current = false;
          event.preventDefault();
          trigger.current?.focus();
          onOpen();
        }}
      >
        <DropdownMenuItem onSelect={() => (chosen.current = true)}>
          <EyeIcon aria-hidden="true" />
          {t('rowMenu.open')}
        </DropdownMenuItem>
        {permissions.can(PERMISSION.employeeRead) ? (
          <DropdownMenuItem onSelect={() => navigate(PEOPLE_PATHS.employeePay(employeeId))}>
            <UserIcon aria-hidden="true" />
            {t('rowMenu.file')}
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
