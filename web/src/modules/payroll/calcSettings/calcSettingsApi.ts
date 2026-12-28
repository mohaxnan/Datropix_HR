import type { ApiClient } from '@datropix/api-client';
import type { CalculationSettingsInput } from './calcSettingsModel';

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
};
