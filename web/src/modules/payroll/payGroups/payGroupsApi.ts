import type { ApiClient, Schemas } from '@datropix/api-client';
import type { PeopleQuery } from './peopleFilterModel';

/** The people of the group, or the others of its legal entity. */
export type PeopleFilter = 'MEMBERS' | 'OTHERS';

const ofGroup = (payGroupId: string) => ({ path: { pay_group_id: payGroupId } });

/** The pay-group calls (T-0250 S1, S3; PROTOCOL §4: the generated client only). Reading needs `payroll.run.read`, changes `payroll.run.manage`. */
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
  /** Whom the group pays in a month (`MEMBERS`; without a month the one it runs next), or who can be added (`OTHERS`, `payroll.run.manage`). */
  members: (client: ApiClient, payGroupId: string, query: { month?: string; who?: PeopleFilter; q?: string; cursor?: string; limit?: number } & PeopleQuery) =>
    client.GET('/v1/payroll/pay-groups/{pay_group_id}/members', { params: { ...ofGroup(payGroupId), query } }),
  /** The departments the legal entity has people in, and those above them. */
  departments: (client: ApiClient, legalEntityId: string) => client.GET('/v1/people/org-units', { params: { query: { legal_entity_id: legalEntityId } } }),
  /** The pay day, where attendance comes from, and the sharing of payslips (T-0280 S1). */
  settings: (client: ApiClient, payGroupId: string) => client.GET('/v1/payroll/pay-groups/{pay_group_id}/settings', { params: ofGroup(payGroupId) }),
  /** Replaces all of them: a field left out is refused. Needs `payroll.component.manage` or the role PAYROLL_ADMIN of the group. */
  setSettings: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupSettingsInput']) =>
    client.PUT('/v1/payroll/pay-groups/{pay_group_id}/settings', { params: ofGroup(payGroupId), body }),
  /** The days of the next three months with this cut-off day; null = the calendar month. Saves nothing (T-0288). */
  cutoffPreview: (client: ApiClient, payGroupId: string, day: number | null) =>
    client.GET('/v1/payroll/pay-groups/{pay_group_id}/settings/cutoff-preview', { params: { ...ofGroup(payGroupId), query: day === null ? {} : { day } } }),
  /** Another last day for one month, or with `to: null` the cut-off day again (T-0288). Answers the settings. */
  setWindow: (client: ApiClient, payGroupId: string, month: string, body: Schemas['PayGroupWindowInput']) =>
    client.PUT('/v1/payroll/pay-groups/{pay_group_id}/windows/{month}', { params: { path: { pay_group_id: payGroupId, month } }, body }),
  /** Who can be chosen as approver or manager; needs `approvals.type.manage` or `platform.role.assign`. */
  candidates: (client: ApiClient, payGroupId: string, cursor?: string) =>
    client.GET('/v1/payroll/pay-groups/{pay_group_id}/candidates', { params: { ...ofGroup(payGroupId), query: { cursor, limit: 100 } } }),
  /** A DRAFT run (or trial run) of the group, by the rules of the runs of a legal entity. */
  createRun: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupRunInput']) =>
    client.POST('/v1/payroll/pay-groups/{pay_group_id}/runs', { params: ofGroup(payGroupId), body }),
  /** Who approves the runs of the group and who works on them (T-0250 S3), with what this reader may change. */
  team: (client: ApiClient, payGroupId: string) => client.GET('/v1/payroll/pay-groups/{pay_group_id}/people', { params: ofGroup(payGroupId) }),
  /** The switch and the approvers in their order; needs `approvals.type.manage`. */
  setApproval: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupApprovalInput']) =>
    client.PUT('/v1/payroll/pay-groups/{pay_group_id}/approval', { params: ofGroup(payGroupId), body }),
  /** The one who reviews its attendance sheets, or nobody (T-0288); needs `platform.role.assign` and the rights of the sheets. */
  setReviewer: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupAttendanceReviewerInput']) =>
    client.PUT('/v1/payroll/pay-groups/{pay_group_id}/attendance-reviewer', { params: ofGroup(payGroupId), body }),
  /** All managers of the group; needs `platform.role.assign` and every right of a role that is given or taken. */
  setManagers: (client: ApiClient, payGroupId: string, body: Schemas['PayGroupManagersInput']) =>
    client.PUT('/v1/payroll/pay-groups/{pay_group_id}/managers', { params: ofGroup(payGroupId), body }),
};
