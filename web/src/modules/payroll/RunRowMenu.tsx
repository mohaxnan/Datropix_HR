import { EllipsisVerticalIcon, FileTextIcon, PanelRightOpenIcon, PlusIcon, UserIcon } from 'lucide-react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { PAYROLL_PATHS } from './paths';
import { ENTRY_KINDS, type EntryKind } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * The ⋮ of a row (T-0235): what can be done for this person from the run, each only when the reader may. The name in the
 * row still opens his pay; the menu gathers the rest in one place.
 */
export function RunRowMenu({
  runId,
  employeeId,
  name,
  hasPayslip,
  onOpen,
  onAdd,
}: {
  runId: string;
  employeeId: string;
  name: string;
  hasPayslip: boolean;
  onOpen: () => void;
  /** Null: the reader may not add to this run, or it is closed. */
  onAdd: ((kind: EntryKind) => void) | null;
}) {
  const { t } = usePayrollTranslation();
  const permissions = usePermissions();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="icon" className="size-8 shrink-0" aria-label={t('rowMenu.label', { name })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={onOpen}>
          <PanelRightOpenIcon aria-hidden="true" />
          {t('rowMenu.open')}
        </DropdownMenuItem>
        {hasPayslip ? (
          <DropdownMenuItem onSelect={() => navigate(PAYROLL_PATHS.payslip(runId, employeeId))}>
            <FileTextIcon aria-hidden="true" />
            {t('rowMenu.payslip')}
          </DropdownMenuItem>
        ) : null}
        {permissions.can(PERMISSION.employeeRead) ? (
          <DropdownMenuItem onSelect={() => navigate(PEOPLE_PATHS.employeePay(employeeId))}>
            <UserIcon aria-hidden="true" />
            {t('rowMenu.file')}
          </DropdownMenuItem>
        ) : null}
        {onAdd ? (
          <>
            <DropdownMenuSeparator />
            {ENTRY_KINDS.map((kind) => (
              <DropdownMenuItem key={kind} onSelect={() => onAdd(kind)}>
                <PlusIcon aria-hidden="true" />
                {t(`rowMenu.add.${kind}`)}
              </DropdownMenuItem>
            ))}
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
