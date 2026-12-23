import type { ApiClient } from '@datropix/api-client';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate, useLocationSearch } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { type DirectoryEmployee, loadEmployeeDirectory } from './employeeDirectory';
import { peopleApi } from './peopleApi';

const ID = /^[0-9a-f-]{36}$/i;

/** `?for=<employee id>` of a staff screen; an invalid value is ignored. */
function readChosenId(search: string): string | null {
  const id = new URLSearchParams(search).get('for');
  return id && ID.test(id) ? id : null;
}

/** From the list the pickers use; a company with more people than one page: the employee himself. */
async function loadOne(client: ApiClient, id: string, mayReadCompany: boolean): Promise<ClientResult<DirectoryEmployee>> {
  const directory = await loadEmployeeDirectory(client, { mayReadCompany, activeOnly: false });
  const known = directory.data?.items.find((employee) => employee.id === id);
  if (known) return { response: directory.response, data: known };
  // The full file has other shapes for some list fields (birth date): only what the list and the file share.
  const one = await peopleApi.getEmployee(client, id);
  if (!one.data) return one;
  const { employee_code, full_name_ar, full_name_en, status } = one.data;
  return { response: one.response, data: { id, employee_code, full_name_ar, full_name_en, status } };
}

/**
 * A staff screen opened with `?for=<employee>` (the request picker, "on behalf of an employee", T-0190):
 * renders `children` once the person's name is known, never before, so nobody files for the wrong one.
 * `clear` takes him out of the URL: neither a reload nor Back opens the dialog again.
 */
export function ForChosenEmployee({
  path,
  allowed,
  children,
}: {
  path: string;
  /** May the user file this request for someone else? */
  allowed: boolean;
  children: (employee: DirectoryEmployee, clear: () => void) => ReactNode;
}) {
  const { t } = useTranslation();
  const id = readChosenId(useLocationSearch());
  if (!id) return null;
  if (!allowed) {
    return (
      <InlineMessage tone="warning" role="alert" className="mb-4">
        {t('chosenEmployee.notAllowed')}
      </InlineMessage>
    );
  }
  return (
    <Chosen key={id} id={id}>
      {(employee) => children(employee, () => navigate(path, { replace: true }))}
    </Chosen>
  );
}

function Chosen({ id, children }: { id: string; children: (employee: DirectoryEmployee) => ReactNode }) {
  const { t } = useTranslation();
  const client = useApiClient();
  const mayReadCompany = usePermissions().can(PERMISSION.employeeRead);
  const { state, reload } = useApiLoad(() => loadOne(client, id, mayReadCompany), [client, id, mayReadCompany]);
  if (state.status === 'loading') return <LoadingState lines={1} />;
  if (state.status === 'ready') return <>{children(state.data)}</>;
  return (
    <InlineMessage tone="warning" role="alert" className="mb-4">
      <p>{t('chosenEmployee.failed')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2" onClick={reload}>
        {t('state.error.retry')}
      </Button>
    </InlineMessage>
  );
}
