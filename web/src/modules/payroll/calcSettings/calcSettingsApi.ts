import type { ApiClient, Schemas } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { type CalculationSettings, type CalculationSettingsInput, type Stated, inputOf, statedParts } from './calcSettingsModel';

const ofGroup = (payGroupId: string) => ({ path: { pay_group_id: payGroupId } });

/**
 * The calculation-settings calls (T-0251 S1; PROTOCOL §4: the generated client only). Reading needs
 * `payroll.run.read`, a change `payroll.component.manage`. `payGroupId` null = the company default.
 */
export const calcSettingsApi = {
  read: (client: ApiClient, payGroupId: string | null) =>
    payGroupId
      ? client.GET('/v1/payroll/pay-groups/{pay_group_id}/calculation-settings', { params: ofGroup(payGroupId) })
      : client.GET('/v1/payroll/calculation-settings'),
  /** Replaces what the scope stated: a setting sent as null is not stated any more. */
  save: (client: ApiClient, payGroupId: string | null, body: CalculationSettingsInput) =>
    payGroupId
      ? client.PUT('/v1/payroll/pay-groups/{pay_group_id}/calculation-settings', { params: ofGroup(payGroupId), body })
      : client.PUT('/v1/payroll/calculation-settings', { body }),
  /** What a day basis and a part month pay, in examples; nothing is saved (T-0287). `wage` in halalas. */
  preview: (client: ApiClient, payGroupId: string | null, basis: string, proration: string, wage: number) =>
    client.POST('/v1/payroll/calculation-settings/preview', {
      body: { pay_group_id: payGroupId, day_basis: basis as Schemas['DayBasis'], monthly_wage: wage, ...statedParts(proration) },
    }),
};

/**
 * `unread` = the read before the save failed, so nothing was sent and nothing is saved. `now` = somebody changed the settings
 * meanwhile: nothing is saved, and these hold now.
 */
export type ChangeOutcome = { ok: true; data: CalculationSettings } | { ok: false; failure: ApiFailure; unread: boolean; now?: CalculationSettings };

const isStale = (failure: ApiFailure) => failure.details.some(({ field, code }) => field === 'expected_version' && code === 'STALE_VERSION');

/** Saves `change` over the settings `now`; the server refuses it when they changed since. */
export async function saveChange(client: ApiClient, payGroupId: string | null, now: CalculationSettings, change: Partial<Stated>): Promise<ChangeOutcome> {
  const saved = await callApi(() => calcSettingsApi.save(client, payGroupId, inputOf(now, change)));
  if (saved.ok) return { ok: true, data: saved.data };
  if (!isStale(saved.failure)) return { ok: false, failure: saved.failure, unread: false };
  const again = await callApi(() => calcSettingsApi.read(client, payGroupId));
  return again.ok ? { ok: false, failure: saved.failure, unread: false, now: again.data } : { ok: false, failure: again.failure, unread: true };
}

const ROUNDS = 3;

/** Saves only what was touched: what is in force now is read first, so what somebody else changed meanwhile stays. */
export async function changeSettings(client: ApiClient, payGroupId: string | null, change: Partial<Stated>): Promise<ChangeOutcome> {
  const read = await callApi(() => calcSettingsApi.read(client, payGroupId));
  if (!read.ok) return { ok: false, failure: read.failure, unread: true };
  let outcome = await saveChange(client, payGroupId, read.data, change);
  for (let round = 1; round < ROUNDS && !outcome.ok && outcome.now; round += 1) outcome = await saveChange(client, payGroupId, outcome.now, change);
  return outcome;
}
