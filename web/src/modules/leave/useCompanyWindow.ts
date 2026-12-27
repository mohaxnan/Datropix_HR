import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { companyHalfDayOf } from './halfDayModel';
import { type CompanyWindow, companyWindowOf } from './requestWindowModel';

/** What the request form reads of the company's leave settings; each null while unknown or not readable. */
export interface CompanyLeaveSettings {
  /** The request window (T-0254 S1). */
  readonly window: CompanyWindow | null;
  /** The half-day switch `leave.half_day_enabled` (T-0253). */
  readonly halfDay: boolean | null;
}

const UNKNOWN: CompanyLeaveSettings = { window: null, halfDay: null };

/**
 * The company's request window (T-0254 S1) and half-day switch (T-0253) for HR recording leave for someone else: read
 * from the settings when the reader may read the leave settings (`platform.settings.read` or the leave settings
 * right). Null while unknown, when `active` is false, or when the settings cannot be read: the form then says no dates,
 * offers what the type allows, and the server decides.
 */
export function useCompanyLeaveSettings(active: boolean): CompanyLeaveSettings {
  const client = useApiClient();
  const permissions = usePermissions();
  const readable = active && (permissions.can(PERMISSION.settingsRead) || permissions.can(PERMISSION.leaveManage));
  const [company, setCompany] = useState<CompanyLeaveSettings>(UNKNOWN);
  useEffect(() => {
    if (!readable) return;
    let live = true;
    void callApi(() => client.GET('/v1/tenancy/settings')).then((outcome) => {
      if (live && outcome.ok) setCompany({ window: companyWindowOf(outcome.data.settings), halfDay: companyHalfDayOf(outcome.data.settings) });
    });
    return () => {
      live = false;
    };
  }, [client, readable]);
  return readable ? company : UNKNOWN;
}
