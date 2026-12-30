import type { Schemas } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';

/** The company pays in riyals, as its setting says. False too when this reader may not read it, or it is a currency these pages have no words for. */
export function usePaidInSar(): boolean {
  const client = useApiClient();
  const { can } = usePermissions();
  const mayRead = can(PERMISSION.settingsRead) || can(PERMISSION.timeShiftManage);
  const { state } = useApiLoad<Settings | null>(
    async () => (mayRead ? client.GET('/v1/tenancy/settings') : ({ data: null, response: new Response() } satisfies ClientResult<null>)),
    [client, mayRead],
  );
  return state.status === 'ready' && state.data?.settings.find(({ key }) => key === 'general.currency')?.value === 'SAR';
}

type Settings = Schemas['CompanySettingsResponse'];
