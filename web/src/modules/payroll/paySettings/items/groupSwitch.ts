import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { payrollApi } from '../../payrollApi';
import type { PayItem, PayItemSetting } from '../../payrollTypes';
import { isUnsure, says } from './itemChanges';
import { settingAsStated } from './itemValue';

// The switch of an addition or a deduction for one pay group (T-0280 S3k, server: `payroll::item_settings`). The list says how each
// item stands there; what else the group states is read when the switch is changed, because all of it is sent again.

/** How an item stands for the group, as the list says it. */
export type GroupState = NonNullable<PayItem['pay_group_setting']>;
/** On or off for the group alone; null: as the company. */
export type GroupSwitch = boolean | null;
export const switchOf = ({ enabled, enabled_inherited }: GroupState): GroupSwitch => (enabled_inherited ? null : enabled);

/** The ready additions no page fills yet: one that is on stays on (server: `payroll::pay_items::NOT_FILLED`). */
const NOT_FILLED: readonly string[] = ['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP'];
/**
 * Why the pay group cannot turn it off, or null. It goes by how the item stands there: the `switch_lock` of the list is that of the
 * company, which may have it off while the group has it on, or the other way round.
 */
export const groupLockOf = ({ kind, code }: Pick<PayItem, 'kind' | 'code'>, state: GroupState) => (state.enabled && kind === 'ADDITION' && NOT_FILLED.includes(code) ? ('NOT_FILLED' as const) : null);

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

/** States the switch of the group; everything else that it states stays. `seen`: the state the question was asked about. */
export async function changeGroupSwitch(client: ApiClient, { kind, code }: Pick<PayItem, 'kind' | 'code'>, group: string, seen: GroupState, enabled: GroupSwitch): Promise<SwitchOutcome> {
  const before = await callApi(() => payrollApi.payItemSetting(client, kind, code, group));
  if (!before.ok) return before.failure.code === 'NOT_FOUND' ? { kind: 'gone' } : isUnsure(before.failure) ? { kind: 'notSaved' } : { kind: 'refused', failure: before.failure };
  const setting = before.data;
  // A try of before whose answer was lost may have saved it.
  if (setting.version !== seen.version) return switchOf(setting) === enabled ? { kind: 'saved', setting } : { kind: 'stale', setting };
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
