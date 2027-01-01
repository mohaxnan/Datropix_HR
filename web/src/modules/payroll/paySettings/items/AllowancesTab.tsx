import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { AllowanceFormPage } from './AllowanceFormPage';
import { NEW_ALLOWANCE, allowanceHref } from './allowancePaths';
import { ItemsCard, usePayItemTasks } from './ItemsCard';

/**
 * The salary with the allowances every company has, then the company's own (T-0280 S2). `&item=` opens the form of one, or of a
 * new one, as a page with a head of its own in place of `head`.
 */
export function AllowancesTab({ head }: { head: ReactNode }) {
  const { t } = usePayrollTranslation();
  const mayPeople = usePermissions().can(PERMISSION.employeeRead);
  const tasks = usePayItemTasks('ALLOWANCE');
  const asked = new URLSearchParams(useLocationSearch()).get('item');
  const { clearMessage, hasMessage } = tasks;
  const left = useRef<string | null>(null);
  // Back from a form that changed nothing, the reader is where he was; a message takes the focus itself.
  useEffect(() => {
    if (asked === left.current) return;
    if (asked) clearMessage();
    else if (!hasMessage) document.querySelector<HTMLElement>(`[data-form-of="${CSS.escape(left.current ?? '')}"]`)?.focus();
    left.current = asked;
  }, [asked, clearMessage, hasMessage]);

  /** The code a new allowance got while its form is still open: the same form goes on under the address of the item. */
  const [given, setGiven] = useState<string | null>(null);
  const onCode = useCallback((code: string | null) => {
    setGiven(code);
    navigate(allowanceHref(code ?? NEW_ALLOWANCE), { replace: true });
  }, []);

  if (asked) return <AllowanceFormPage key={asked === given ? NEW_ALLOWANCE : asked} asked={asked} tasks={tasks} onCode={onCode} />;
  return (
    <>
      {head}
      <div className="flex flex-col gap-6">
        {tasks.message}
        <ItemsCard tasks={tasks} kind="ALLOWANCE" section="FIXED" />
        <ItemsCard tasks={tasks} kind="ALLOWANCE" section="REMAINING" add>
          <p className="max-w-prose text-sm text-muted-foreground">
            {t('paySettings.items.giveAllowance')}{' '}
            {mayPeople ? (
              <Link href="/people/employees" className="inline-flex items-center underline underline-offset-4 hover:no-underline max-md:min-h-11">
                {t('paySettings.items.openPeople')}
              </Link>
            ) : null}
          </p>
        </ItemsCard>
        {tasks.dialog}
      </div>
    </>
  );
}
