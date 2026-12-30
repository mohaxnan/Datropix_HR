import { CirclePauseIcon, CirclePlayIcon, EllipsisVerticalIcon, EyeIcon, PencilIcon, UserIcon } from 'lucide-react';
import { useRef } from 'react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PERMISSION } from '@/lib/permissions';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { usePayrollTranslation } from './usePayrollTranslation';
import { useRecordRights } from './groupRights';

/**
 * The ⋮ of a row (T-0235, T-0278 S3): his details and his file, each only when the reader may. Amounts are added in the
 * columns of the table; his payslip is in his details. Then his salary from a date on (S6), and last, apart and in red, its stop.
 */
export function RunRowMenu({
  employeeId,
  whoseIds,
  onOpen,
  onEditSalary = null,
  salary = null,
}: {
  employeeId: string;
  /** The ids of the elements in the row that show whose row it is (his name, his employee number). */
  whoseIds: string;
  onOpen: () => void;
  /** Changes what he is paid from a date on; null = not here, or not for this reader. */
  onEditSalary?: (() => void) | null;
  /** Stops his salary, or pays it again when this run holds it; null = not here, or not for this reader. */
  salary?: { held: boolean; onChoose: () => void } | null;
}) {
  const { t } = usePayrollTranslation();
  const permissions = useRecordRights();
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef<(() => void) | null>(null);
  return (
    <DropdownMenu>
      {/* Name and number are the button's description, not its label: a screen reader tells the rows' menus apart (also
          for a reader who sees no names), and the name stays the label of one button only, the one that opens his pay. */}
      <DropdownMenuTrigger asChild>
        <Button ref={trigger} type="button" variant="ghost" size="icon" className="size-8 shrink-0 max-md:size-11" aria-label={t('rowMenu.label')} aria-describedby={whoseIds}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        // What was chosen opens once the menu is gone: it gives the focus back to its button, not to a menu item that is no more.
        onCloseAutoFocus={(event) => {
          const open = chosen.current;
          if (!open) return;
          chosen.current = null;
          event.preventDefault();
          trigger.current?.focus();
          open();
        }}
      >
        <DropdownMenuItem onSelect={() => (chosen.current = onOpen)}>
          <EyeIcon aria-hidden="true" />
          {t('rowMenu.open')}
        </DropdownMenuItem>
        {permissions.can(PERMISSION.employeeRead) ? (
          <DropdownMenuItem onSelect={() => navigate(PEOPLE_PATHS.employeePay(employeeId))}>
            <UserIcon aria-hidden="true" />
            {t('rowMenu.file')}
          </DropdownMenuItem>
        ) : null}
        {onEditSalary ? (
          <DropdownMenuItem onSelect={() => (chosen.current = onEditSalary)}>
            <PencilIcon aria-hidden="true" />
            {t('editSalary.title')}
          </DropdownMenuItem>
        ) : null}
        {salary ? (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem className="text-danger-fg" onSelect={() => (chosen.current = salary.onChoose)}>
              {salary.held ? <CirclePlayIcon aria-hidden="true" /> : <CirclePauseIcon aria-hidden="true" />}
              {t(salary.held ? 'rowMenu.payAgain' : 'rowMenu.stop')}
            </DropdownMenuItem>
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
