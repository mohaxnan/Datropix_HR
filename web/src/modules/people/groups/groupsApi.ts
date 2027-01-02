import type { ApiClient, Schemas } from '@datropix/api-client';

export type Group = Schemas['Group'];
export type GroupSummary = Schemas['GroupSummary'];
export type GroupInput = Schemas['GroupInput'];
export type GroupMembershipInput = Schemas['GroupMembershipInput'];
export type GroupMembers = Schemas['GroupMembers'];
export type GroupMember = Schemas['GroupMember'];
export type GroupUse = Schemas['GroupUse'];
export type GroupUseKind = Schemas['GroupUseKind'];
export type GroupRules = Schemas['GroupRules'];
export type GroupRuleSet = Schemas['GroupRuleSet'];
export type GroupCondition = Schemas['GroupCondition'];
export type GroupConditionField = Schemas['GroupConditionField'];
export type GroupKind = Schemas['GroupKind'];
export type NamedMode = Schemas['NamedMode'];

/** Every employee-group call (T-0172; PROTOCOL §4: the generated client only). */
export const groupsApi = {
  list: (client: ApiClient) => client.GET('/v1/people/groups'),
  get: (client: ApiClient, id: string) => client.GET('/v1/people/groups/{group_id}', { params: { path: { group_id: id } } }),
  create: (client: ApiClient, body: GroupInput) => client.POST('/v1/people/groups', { body }),
  /** `expectedVersion`: the group's `version` on the screen; another one now = 409 STALE_VERSION. */
  update: (client: ApiClient, id: string, body: GroupInput, expectedVersion: number) =>
    client.PUT('/v1/people/groups/{group_id}', { params: { path: { group_id: id }, query: { expected_version: expectedVersion } }, body }),
  /** 204 has no body: `data` is `true` when the status says it went. */
  remove: async (client: ApiClient, id: string, expectedVersion: number) => {
    const result = await client.DELETE('/v1/people/groups/{group_id}', { params: { path: { group_id: id }, query: { expected_version: expectedVersion } } });
    return { ...result, data: result.response.ok ? true : undefined };
  },
  members: (client: ApiClient, id: string) => client.GET('/v1/people/groups/{group_id}/members', { params: { path: { group_id: id } } }),
  uses: (client: ApiClient, id: string) => client.GET('/v1/people/groups/{group_id}/uses', { params: { path: { group_id: id } } }),
  /** Who an unsaved definition holds today, and why. */
  preview: (client: ApiClient, body: GroupMembershipInput) => client.POST('/v1/people/groups/preview', { body }),
};
