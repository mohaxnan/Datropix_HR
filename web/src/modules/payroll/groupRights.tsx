import { type ReactNode, useEffect, useState } from 'react';
import { ApiFailureState, DeniedState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { type GroupRight, PERMISSION_OF_RIGHT, usePayGroupRoles } from '@/lib/payGroupRoles';
import { PERMISSION, type Permissions, usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { PAYROLL_PATHS } from './paths';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * What the reader may do in ONE pay group (T-0280 S1c): by his company-wide permission, or by his role in that group.
 * Only for what the server takes a role for (`GroupRight`). Everything else of payroll (skip, delete and reopen a run,
 * holds, corrections, carried salaries, company names, moving people, the lists of the whole company) is asked with
 * `usePermissions` and stays closed to a role.
 */
export function useGroupRights() {
  const { can } = usePermissions();
  const { state } = usePayGroupRoles();
  const groups = state.status === 'ready' ? state.groups : [];
  return {
    may: (right: GroupRight, payGroupId: string | null | undefined): boolean =>
      can(PERMISSION_OF_RIGHT[right]) || groups.some((group) => group.pay_group_id === payGroupId && group.rights.includes(right)),
    /** By his roles alone: he sees his groups, and nothing of the whole company. */
    byRole: !can(PERMISSION_OF_RIGHT.VIEW) && groups.some(({ rights }) => rights.includes('VIEW')),
  };
}

/**
 * The records of somebody else (his file, leave, loan, attendance) that a payroll page leads to. Who has only the role of
 * an employee holds these codes for himself: they open nothing about the people of the group he pays.
 */
export function useRecordRights(): Permissions {
  const permissions = usePermissions();
  return useSelfServiceOnly() ? NOTHING : permissions;
}

const NOTHING: Permissions = { can: () => false };

/** Whether a link to the place where something is put right opens for this reader. */
export function useMayOpen(): (href: string) => boolean {
  const { can } = usePermissions();
  const records = useRecordRights();
  return (href) =>
    can(PERMISSION.payrollRunRead) ||
    href.startsWith(`${PAYROLL_PATHS.runs}/`) ||
    (href.startsWith('/people/') && records.can(PERMISSION.employeeRead)) ||
    (href.startsWith('/admin/company') && can(PERMISSION.companyRead));
}

/** The same as `useGroupRights`, for the group of one run. */
export function useRunRights(run: { pay_group_id?: string | null }) {
  const { may } = useGroupRights();
  return (right: GroupRight): boolean => may(right, run.pay_group_id);
}

/**
 * Around a payroll page that a role in a pay group opens. Until the roles are known nothing is shown, so no button is
 * offered or missing wrongly; when they cannot be read, that is said, with a way to try again. `needsRole`: without a role,
 * and without the right in the company, there is nothing here. `group`: the page of that group; without a role in it the
 * answer is the same whether the group is there or not. With neither the server answers for the run that is asked for.
 */
export function RolesGate({ needsRole = false, group, children }: { needsRole?: boolean; group?: string; children: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const { state, refresh } = usePayGroupRoles();
  const { byRole, may } = useGroupRights();
  const company = can(PERMISSION_OF_RIGHT.VIEW);
  const [asked, setAsked] = useState<{ failure: ApiFailure | null } | null>(null);
  const [turn, setTurn] = useState(0);
  // Every page asks again: a role may have been given or taken since the last one.
  useEffect(() => {
    let active = true;
    void refresh().then((failure) => (active && !company ? setAsked({ failure }) : undefined));
    return () => {
      active = false;
    };
  }, [refresh, turn, company]);
  const again = () => {
    setAsked(null);
    setTurn((n) => n + 1);
  };

  if (company) {
    // He reads the runs of every group; only a right that a role adds to that may be missing.
    return (
      <>
        {state.status === 'failed' ? (
          <InlineMessage tone="warning" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
            <p className="min-w-0 flex-1 basis-60">{t('roles.failed')}</p>
            <Button type="button" variant="outline" className="max-md:h-11" onClick={again}>
              {t('roles.retry')}
            </Button>
          </InlineMessage>
        ) : null}
        {children}
      </>
    );
  }
  if (state.status === 'ready' && (group ? may('VIEW', group) : byRole || !needsRole)) return children;
  if (!asked || state.status === 'loading') return <LoadingState lines={8} />;
  const failure = asked.failure ?? (state.status === 'failed' ? state.failure : null);
  return failure ? <ApiFailureState failure={failure} onRetry={again} /> : <DeniedState />;
}

/** The page of a run, which the server opened: once the reader could see it and his role is taken, it closes. */
export function WhileInView({ payGroupId, children }: { payGroupId: string | null | undefined; children: ReactNode }) {
  const sees = useGroupRights().may('VIEW', payGroupId);
  const [saw, setSaw] = useState(sees);
  if (sees && !saw) setSaw(true);
  return saw && !sees ? <DeniedState /> : children;
}
