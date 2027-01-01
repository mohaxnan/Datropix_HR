import type { ApiClient } from '@datropix/api-client';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { payrollApi } from '../../payrollApi';
import type { PayItem, PayItemSetting } from '../../payrollTypes';
import { isUnsure, says } from './itemChanges';
import { settingAsStated } from './itemValue';

// The switch of an addition or a deduction for one pay group (T-0280 S3k, server: `payroll::item_settings`).

/** On or off for the group alone; null: as the company. */
export type GroupSwitch = boolean | null;
export const switchOf = ({ enabled, enabled_inherited }: PayItemSetting): GroupSwitch => (enabled_inherited ? null : enabled);

/** So many settings are asked for at a time: the server has no list of them. */
const AT_ONCE = 6;

type Read = CallOutcome<PayItemSetting>;

/** The setting of each item for the group, by its code. Without a group nothing is asked. */
export function useGroupSettings(items: readonly PayItem[], group: string) {
  const client = useApiClient();
  const [read, setRead] = useState<{ of: string; answers: Readonly<Record<string, Read>> } | null>(null);
  const [turn, setTurn] = useState(0);
  // The company's switch is in the version of the list: a group that follows it is read again.
  const wanted = JSON.stringify(group ? [group, turn, ...items.filter(({ joined_into }) => !joined_into).map(({ kind, code, version }) => [kind, code, version])] : []);
  useEffect(() => {
    const [of, , ...rows] = JSON.parse(wanted) as [string?, number?, ...Array<[PayItem['kind'], string, number]>];
    if (!of) return;
    let current = true;
    const answers: Record<string, Read> = {};
    const left = [...rows];
    const next = async () => {
      for (let row = left.shift(); row && current; row = left.shift()) {
        const [kind, code] = row;
        answers[code] = await callApi(() => payrollApi.payItemSetting(client, kind, code, of));
      }
    };
    void Promise.all(Array.from({ length: AT_ONCE }, next)).then(() => {
      if (current) setRead({ of, answers });
    });
    return () => {
      current = false;
    };
  }, [client, wanted]);

  const mine = group !== '' && read?.of === group ? read.answers : null;
  const settings = useMemo(() => new Map(Object.entries(mine ?? {}).flatMap(([code, one]) => (one.ok ? [[code, one.data] as const] : []))), [mine]);
  return {
    loading: group !== '' && mine === null,
    failed: Object.values(mine ?? {}).some((one) => !one.ok),
    settings,
    reload: useCallback(() => setTurn((before) => before + 1), []),
    keep: (setting: PayItemSetting) => setRead((before) => before && { ...before, answers: { ...before.answers, [setting.code]: { ok: true, data: setting } } }),
  };
}

export type SwitchOutcome =
  | { kind: 'saved'; setting: PayItemSetting }
  /** Somebody else was faster; `setting` is how it stands now. Nothing was saved. */
  | { kind: 'stale'; setting: PayItemSetting }
  | { kind: 'notSaved' }
  | { kind: 'unknown' }
  /** The item or the pay group is not there any more, or the item was joined into another. */
  | { kind: 'gone' }
  /** Runs that were not sent have an amount of it. */
  | { kind: 'inRuns'; runs: Array<{ id: string; month: string }> }
  | { kind: 'refused'; failure: ApiFailure };

/** States the switch of the group; everything else that it states stays. */
export async function changeGroupSwitch(client: ApiClient, setting: PayItemSetting, enabled: GroupSwitch): Promise<SwitchOutcome> {
  const { kind, code, pay_group_id: group } = setting;
  const outcome = await callApi(() => payrollApi.setPayItemSetting(client, kind, code, group, { ...settingAsStated(setting), enabled }));
  if (outcome.ok) return { kind: 'saved', setting: outcome.data };
  const { failure } = outcome;
  if (failure.code === 'NOT_FOUND' || says(failure, 'NAME_JOINED')) return { kind: 'gone' };
  if (says(failure, 'IN_OPEN_RUN')) return { kind: 'inRuns', runs: failure.details.flatMap(({ field, code: month }) => (field.startsWith('open_run:') ? [{ id: field.slice('open_run:'.length), month }] : [])) };
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const now = await callApi(() => payrollApi.payItemSetting(client, kind, code, group));
  if (!now.ok) return now.failure.code === 'NOT_FOUND' ? { kind: 'gone' } : { kind: 'unknown' };
  if (switchOf(now.data) === enabled) return { kind: 'saved', setting: now.data };
  return now.data.version === setting.version ? { kind: 'notSaved' } : { kind: 'stale', setting: now.data };
}
