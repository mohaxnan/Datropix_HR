import type { ApiClient, Schemas } from '@datropix/api-client';

export type PunchLocationGroup = Schemas['PunchLocationGroup'];
export type PunchLocationGroupInput = Schemas['PunchLocationGroupInput'];
export type WorkLocationFenceInput = Schemas['WorkLocationFenceInput'];
export type EffectivePunchPolicy = Schemas['EffectivePunchPolicy'];
export type PunchPolicySource = Schemas['PunchPolicySource'];
export type PunchSide = Schemas['PunchSide'];

/** Every call of the punch places screens (T-0242 S1; PROTOCOL §4: the generated client only). */
export const punchPlacesApi = {
  setFence: (client: ApiClient, locationId: string, body: WorkLocationFenceInput) =>
    client.PUT('/v1/people/work-locations/{work_location_id}/fence', { params: { path: { work_location_id: locationId } }, body }),
  clearFence: (client: ApiClient, locationId: string, expectedVersion: number) =>
    client.DELETE('/v1/people/work-locations/{work_location_id}/fence', {
      params: { path: { work_location_id: locationId }, query: { expected_version: expectedVersion } },
    }),
  listGroups: (client: ApiClient) => client.GET('/v1/time/punch-location-groups'),
  createGroup: (client: ApiClient, body: PunchLocationGroupInput) => client.POST('/v1/time/punch-location-groups', { body }),
  updateGroup: (client: ApiClient, id: string, body: PunchLocationGroupInput) =>
    client.PUT('/v1/time/punch-location-groups/{group_id}', { params: { path: { group_id: id } }, body }),
  removeGroup: (client: ApiClient, id: string, expectedVersion: number) =>
    client.DELETE('/v1/time/punch-location-groups/{group_id}', { params: { path: { group_id: id }, query: { expected_version: expectedVersion } } }),
  effective: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/time/employees/{employee_id}/punch-policy/effective', { params: { path: { employee_id: employeeId } } }),
  setOverride: (client: ApiClient, employeeId: string, policyId: string, expectedVersion: number | null) =>
    client.PUT('/v1/time/employees/{employee_id}/punch-policy', {
      params: { path: { employee_id: employeeId } },
      body: { policy_id: policyId, expected_version: expectedVersion },
    }),
  clearOverride: (client: ApiClient, employeeId: string, expectedVersion: number) =>
    client.DELETE('/v1/time/employees/{employee_id}/punch-policy', {
      params: { path: { employee_id: employeeId }, query: { expected_version: expectedVersion } },
    }),
};
