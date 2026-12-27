import type { ApiClient, Schemas } from '@datropix/api-client';

/** A new hire fills his own file before day one (T-0264 S1; HR's review and publish: S2). Contract: tags `people` (HR) and `prehire` (the person). */
export type PrehireSection = Schemas['PrehireSection'];
export type PrehireStatus = Schemas['PrehireStatus'];
export type PrehireForm = Schemas['PrehireForm'];
export type PrehireFormField = Schemas['PrehireFormField'];
export type PrehireFormInput = Schemas['PrehireFormInput'];
export type PrehirePaperType = Schemas['PrehirePaperType'];
export type PrehirePaper = Schemas['PrehirePaper'];
export type PrehireSpace = Schemas['PrehireSpace'];
export type PrehireStatusResponse = Schemas['PrehireStatusResponse'];
export type PrehireInviteResponse = Schemas['PrehireInviteResponse'];
export type PrehireOwn = Schemas['PrehireOwn'];
export type PrehireData = Schemas['PrehireData'];
export type InviteView = Schemas['InviteView'];
// HR's review of a sent file (T-0264 S2).
export type PrehireReview = Schemas['PrehireReview'];
export type PrehireSectionReview = Schemas['PrehireSectionReview'];
export type PrehireSignIn = Schemas['PrehireSignIn'];
export type PrehirePaperList = Schemas['PrehirePaperList'];

/** The files of one paper: `/v1/files` with this owner type and the paper's id. */
export const PAPER_OWNER_TYPE = 'prehire_paper';
/** The same papers once published: on the employee's file (`listEmployeeHirePapers`). */
export const HIRE_PAPER_OWNER_TYPE = 'employee_hire_paper';

const draft = (id: string) => ({ params: { path: { draft_id: id } } });

export const prehireApi = {
  // HR, on a draft (people.employee.write over the whole company).
  status: (client: ApiClient, draftId: string) => client.GET('/v1/people/employee-drafts/{draft_id}/prehire', draft(draftId)),
  invite: (client: ApiClient, draftId: string, email: string, sections: readonly PrehireSection[]) =>
    client.POST('/v1/people/employee-drafts/{draft_id}/prehire/invite', { ...draft(draftId), body: { email, sections: [...sections] } }),
  resend: (client: ApiClient, draftId: string) => client.POST('/v1/people/employee-drafts/{draft_id}/prehire/resend', draft(draftId)),
  cancel: (client: ApiClient, draftId: string) => client.POST('/v1/people/employee-drafts/{draft_id}/prehire/cancel', draft(draftId)),
  // HR, the review of a sent file (S2; people.employee.write over the whole company, personal rights for private fields).
  review: (client: ApiClient, draftId: string) => client.GET('/v1/people/employee-drafts/{draft_id}/prehire/review', draft(draftId)),
  decide: (client: ApiClient, draftId: string, section: PrehireSection, body: { version: number; accepted: boolean; data: PrehireData | null }) =>
    client.PUT('/v1/people/employee-drafts/{draft_id}/prehire/review/{section}', { params: { path: { draft_id: draftId, section } }, body }),
  sendBack: (client: ApiClient, draftId: string, version: number, reason: string) =>
    client.POST('/v1/people/employee-drafts/{draft_id}/prehire/return', { ...draft(draftId), body: { version, reason } }),
  publish: (client: ApiClient, draftId: string, body: { version: number; draft_version: number; sign_in: PrehireSignIn }) =>
    client.POST('/v1/people/employee-drafts/{draft_id}/prehire/publish', { ...draft(draftId), body }),
  hirePapers: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/people/employees/{employee_id}/hire-papers', { params: { path: { employee_id: employeeId } } }),
  // HR, the company's form.
  form: (client: ApiClient) => client.GET('/v1/people/prehire-form'),
  saveForm: (client: ApiClient, body: PrehireFormInput) => client.PUT('/v1/people/prehire-form', { body }),
  // The person, in his own space.
  own: (client: ApiClient) => client.GET('/v1/prehire/me'),
  acceptPrivacy: (client: ApiClient, version: string) => client.POST('/v1/prehire/me/privacy', { body: { version } }),
  save: (client: ApiClient, version: number, data: PrehireData) => client.PUT('/v1/prehire/me/submission', { body: { version, data } }),
  submit: (client: ApiClient, version: number) => client.POST('/v1/prehire/me/submit', { body: { version } }),
};
