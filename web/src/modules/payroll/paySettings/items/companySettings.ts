import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION } from '@/lib/permissions';
import { type SettingChange, type SettingView, sameValue } from '@/modules/settings/settingsModel';

// Company settings that stand among the pay components. The server keeps no version of them: what is saved last wins.
// So a change is compared with the value of the moment before it is sent, and looked for again when no answer came.

export type SettingsSaved =
  | { kind: 'saved'; settings: SettingView[] }
  /** Somebody else changed these meanwhile: nothing was sent, `settings` are the values of now. */
  | { kind: 'stale'; settings: SettingView[]; changed: SettingView[] }
  /** Not saved, and the server said why (or could not be asked before anything was sent). */
  | { kind: 'failed'; failure: ApiFailure }
  /** Sent, and no answer says what became of it. `settings`: the values of now, null = not read. */
  | { kind: 'unknown'; settings: SettingView[] | null };

/** No answer, or one that does not say whether it was saved. */
const isUnsure = ({ code }: ApiFailure) => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code);

const valueIn = (settings: readonly SettingView[], key: string) => settings.find((setting) => setting.key === key)?.value;

export async function saveSettings(client: ApiClient, seen: readonly SettingView[], changes: readonly SettingChange[]): Promise<SettingsSaved> {
  const read = () => callApi(() => client.GET('/v1/tenancy/settings'));
  const holds = (settings: readonly SettingView[]) => changes.every(({ key, value }) => sameValue(valueIn(settings, key), value));
  const now = await read();
  if (!now.ok) return { kind: 'failed', failure: now.failure };
  const changed = now.data.settings.filter(({ key, value }) => changes.some((change) => change.key === key && !sameValue(change.value, value)) && !sameValue(valueIn(seen, key), value));
  if (changed.length > 0) return { kind: 'stale', settings: now.data.settings, changed };
  const sent = await callApi(() => client.PATCH('/v1/tenancy/settings', { body: { changes: [...changes] } }));
  if (sent.ok) {
    // The answer lists only the groups this reader may read.
    const fresh = new Map(sent.data.settings.map((setting) => [setting.key, setting]));
    return { kind: 'saved', settings: now.data.settings.map((setting) => fresh.get(setting.key) ?? setting) };
  }
  if (!isUnsure(sent.failure)) return { kind: 'failed', failure: sent.failure };
  const after = await read();
  if (!after.ok) return { kind: 'unknown', settings: null };
  return holds(after.data.settings) ? { kind: 'saved', settings: after.data.settings } : { kind: 'unknown', settings: after.data.settings };
}

/** Who may read the settings of a group: the readers of all settings and whoever changes the group. */
export const mayReadSettings = (can: (code: string) => boolean, change: string) => can(PERMISSION.settingsRead) || can(PERMISSION.settingsUpdate) || can(change);

export function useCompanySettings() {
  const client = useApiClient();
  return useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
}
