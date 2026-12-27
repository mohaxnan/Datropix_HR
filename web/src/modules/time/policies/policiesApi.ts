import type { ApiClient } from '@datropix/api-client';
import type { TimePolicyInput, TimePolicyKind } from './policyModel';

/** Every call of the attendance policies (T-0237; PROTOCOL §4: the generated client only). */
export const policiesApi = {
  /** The first read of a kind writes its default policy on the server. */
  list: (client: ApiClient, kind: TimePolicyKind) => client.GET('/v1/time/policies', { params: { query: { kind } } }),
  create: (client: ApiClient, body: TimePolicyInput) => client.POST('/v1/time/policies', { body }),
  update: (client: ApiClient, id: string, body: TimePolicyInput) =>
    client.PUT('/v1/time/policies/{policy_id}', { params: { path: { policy_id: id } }, body }),
  remove: (client: ApiClient, id: string, expectedVersion: number) =>
    client.DELETE('/v1/time/policies/{policy_id}', { params: { path: { policy_id: id }, query: { expected_version: expectedVersion } } }),
  order: (client: ApiClient, kind: TimePolicyKind, ids: string[]) => client.POST('/v1/time/policies/order', { body: { kind, policy_ids: ids } }),
  /** Who the policy as it would be saved names together with another one; nothing is stored. `policyId`: the one being changed. */
  conflicts: (client: ApiClient, body: TimePolicyInput, policyId?: string) =>
    client.POST('/v1/time/policies/conflicts', { params: { query: policyId ? { policy_id: policyId } : {} }, body }),
  effective: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/time/policies/effective', { params: { query: { employee_id: employeeId } } }),
};
