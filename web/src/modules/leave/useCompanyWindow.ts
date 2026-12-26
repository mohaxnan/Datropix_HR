import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { type CompanyWindow, companyWindowOf } from './requestWindowModel';

/**
 * The company's request window (T-0254 S1) for HR recording leave for someone else: read from the settings when the
 * reader may read the leave settings (`platform.settings.read` or the leave settings right). Null while unknown, when
 * `active` is false, or when the settings cannot be read: the form then says no dates and the server decides.
 */
export function useCompanyWindow(active: boolean): CompanyWindow | null {
  const client = useApiClient();
  const permissions = usePermissions();
  const readable = active && (permissions.can(PERMISSION.settingsRead) || permissions.can(PERMISSION.leaveManage));
  const [company, setCompany] = useState<CompanyWindow | null>(null);
  useEffect(() => {
    if (!readable) return;
    let live = true;
    void callApi(() => client.GET('/v1/tenancy/settings')).then((outcome) => {
      if (live && outcome.ok) setCompany(companyWindowOf(outcome.data.settings));
    });
    return () => {
      live = false;
    };
  }, [client, readable]);
  return readable ? company : null;
}
