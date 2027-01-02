import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { eosApi } from '../eosApi';
import { useEosTranslation } from '../useEosTranslation';
import type { Said } from './SettingParts';
import { type GroupLeavePayInput, type Saved, type SettlementSettings, type SettlementSettingsInput, leavePayStands, saveAndLook } from './settingsModel';

type Change = Partial<Omit<SettlementSettingsInput, 'expected_version'>>;
/** What was changed last: what is said about it stands there. */
export type Place = keyof Change | `leave_pay:${string}`;

/** The settings of the company about settlements. Each change is saved at once, one at a time. */
export function useSettings() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => eosApi.settings(client), [client]);
  const [saving, setSaving] = useState(false);
  const [said, setSaid] = useState<{ place: Place; said: Said } | null>(null);
  const now = state.status === 'ready' ? state.data : null;

  async function run(place: Place, save: () => Promise<Saved<SettlementSettings>>): Promise<Saved<SettlementSettings>['kind']> {
    setSaving(true);
    setSaid(null);
    const outcome = await save();
    setSaving(false);
    if (outcome.kind !== 'refused' && outcome.now) setData(outcome.now);
    const tone = { saved: 'success', stale: 'warning', unknown: 'warning', refused: 'danger' } as const;
    const unread = outcome.kind !== 'refused' && outcome.now === null;
    setSaid({ place, said: { tone: tone[outcome.kind], text: t(`settings.said.${outcome.kind === 'refused' && outcome.failure.kind === 'denied' ? 'denied' : unread ? `${outcome.kind}Unread` : outcome.kind}`) } });
    return outcome.kind;
  }

  return {
    state,
    reload,
    saving,
    saidAt: (place: Place) => (said?.place === place ? said.said : null),
    change(change: Change) {
      if (!now) return;
      const place = Object.keys(change)[0] as Place;
      const body: SettlementSettingsInput = { final_needs_sheet: now.final_needs_sheet, leave_needs_sheet: now.leave_needs_sheet, advance_min_days: now.advance_min_days, ...change, expected_version: now.version };
      void run(place, () =>
        saveAndLook(
          () => callApi(() => eosApi.saveSettings(client, body)),
          () => callApi(() => eosApi.settings(client)),
          (fresh) => Object.entries(change).every(([key, value]) => fresh[key as keyof Change] === value),
        ),
      );
    },
    changeLeavePay(groupId: string, body: GroupLeavePayInput) {
      return run(`leave_pay:${groupId}`, () =>
        saveAndLook(
          () => callApi(() => eosApi.saveLeavePay(client, groupId, body)),
          () => callApi(() => eosApi.settings(client)),
          (fresh) => leavePayStands(fresh, groupId, body),
        ),
      );
    },
  };
}
