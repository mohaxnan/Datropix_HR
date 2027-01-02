import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import type { LeaveTypeNames } from './SettingControl';

/** The names of the leave types for the setting that lists them; undefined while read or not wanted, null = not readable. */
export function useLeaveTypeNames(wanted: boolean): LeaveTypeNames | null | undefined {
  const client = useApiClient();
  const { i18n } = useAdminTranslation();
  const [types, setTypes] = useState<ReadonlyArray<{ code: string; name_ar: string; name_en: string }> | null>();
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    void callApi(() => client.GET('/v1/leave/types')).then((outcome) => {
      if (current) setTypes(outcome.ok ? outcome.data.items : null);
    });
    return () => {
      current = false;
    };
  }, [client, wanted]);
  const english = i18n.language.startsWith('en');
  return types && new Map(types.map((type) => [type.code, english ? type.name_en : type.name_ar]));
}
