import type { ApiClient, Schemas } from '@datropix/api-client';

const ofGroup = (payGroupId: string) => ({ path: { pay_group_id: payGroupId } });

/** The pay-group calls (T-0250 S1; PROTOCOL §4: the generated client only). Reading needs `payroll.run.read`, changes `payroll.run.manage`. */
export const payGroupsApi = {
  /** Every group of the company, or of one legal entity: the default group first, then by Arabic name. */
  list: (client: ApiClient, legalEntityId?: string | null) =>
    client.GET('/v1/payroll/pay-groups', { params: { query: legalEntityId ? { legal_entity_id: legalEntityId } : {} } }),
  create: (client: ApiClient, body: Schemas['PayGroupInput']) => client.POST('/v1/payroll/pay-groups', { body }),
  /** A new name, or on / off; a field left out stays. */
  update: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupPatch']) =>
    client.PATCH('/v1/payroll/pay-groups/{pay_group_id}', { params: ofGroup(payGroupId), body }),
  /** The employee is paid by this group from `from_month` on. */
  place: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupMemberInput']) =>
    client.POST('/v1/payroll/pay-groups/{pay_group_id}/members', { params: ofGroup(payGroupId), body }),
  /** A DRAFT run (or trial run) of the group, by the rules of the runs of a legal entity. */
  createRun: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupRunInput']) =>
    client.POST('/v1/payroll/pay-groups/{pay_group_id}/runs', { params: ofGroup(payGroupId), body }),
};
