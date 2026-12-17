import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';

/** The fuller employee file (T-0200): shapes and calls, the generated client only (PROTOCOL §4). */
export type EmployeeContact = Schemas['EmployeeContact'];
export type EmployeeHome = Schemas['EmployeeHome'];
export type NationalAddress = Schemas['NationalAddress'];
export type HomeCountryAddress = Schemas['HomeCountryAddress'];
export type EmergencyContact = Schemas['EmergencyContact'];
export type EmergencyContactInput = Schemas['EmergencyContactInput'];
export type EmergencyRelationship = Schemas['EmergencyRelationship'];
export type Dependant = Schemas['Dependant'];
export type DependantInput = Schemas['DependantInput'];
export type DependantPurpose = Schemas['DependantPurpose'];
export type DependantRelationship = Schemas['DependantRelationship'];
export type Qualification = Schemas['Qualification'];
export type QualificationInput = Schemas['QualificationInput'];
export type QualificationLevel = Schemas['QualificationLevel'];

/** The server's limits (409 LIMIT_REACHED beyond them). */
export const MAX_EMERGENCY_CONTACTS = 5;
export const MAX_DEPENDANTS = 30;
export const MAX_QUALIFICATIONS = 50;

const employee = (id: string) => ({ params: { path: { employee_id: id } } });

/** 204 has no body: success is the status alone. */
export async function withoutBody(call: Promise<{ error?: unknown; response: Response }>): Promise<ClientResult<true>> {
  const result = await call;
  return { ...result, data: result.response.ok ? true : undefined };
}

export const fileApi = {
  /** The chosen parts of the file on paper (T-0210). The server records every print. */
  summaryPdf: (client: ApiClient, id: string, body: Schemas['PersonSummaryInput']) =>
    client.POST('/v1/people/employees/{employee_id}/summary/pdf', { ...employee(id), body, parseAs: 'blob' }),
  getContact: (client: ApiClient, id: string) => client.GET('/v1/people/employees/{employee_id}/contact', employee(id)),
  putContact: (client: ApiClient, id: string, body: EmployeeContact) =>
    client.PUT('/v1/people/employees/{employee_id}/contact', { ...employee(id), body }),
  getHome: (client: ApiClient, id: string) => client.GET('/v1/people/employees/{employee_id}/home', employee(id)),
  /** Replaces all three parts: send the ones that did not change too. */
  putHome: (client: ApiClient, id: string, body: EmployeeHome) =>
    client.PUT('/v1/people/employees/{employee_id}/home', { ...employee(id), body }),
  listEmergency: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/emergency-contacts', employee(id)),
  saveEmergency: (client: ApiClient, id: string, contactId: string | null, body: EmergencyContactInput) =>
    contactId
      ? client.PUT('/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}', {
          params: { path: { employee_id: id, contact_id: contactId } },
          body,
        })
      : client.POST('/v1/people/employees/{employee_id}/emergency-contacts', { ...employee(id), body }),
  deleteEmergency: (client: ApiClient, id: string, contactId: string) =>
    withoutBody(
      client.DELETE('/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}', {
        params: { path: { employee_id: id, contact_id: contactId } },
      }),
    ),
  listDependants: (client: ApiClient, id: string) => client.GET('/v1/people/employees/{employee_id}/dependants', employee(id)),
  saveDependant: (client: ApiClient, id: string, dependantId: string | null, body: DependantInput) =>
    dependantId
      ? client.PUT('/v1/people/employees/{employee_id}/dependants/{dependant_id}', {
          params: { path: { employee_id: id, dependant_id: dependantId } },
          body,
        })
      : client.POST('/v1/people/employees/{employee_id}/dependants', { ...employee(id), body }),
  deleteDependant: (client: ApiClient, id: string, dependantId: string) =>
    withoutBody(
      client.DELETE('/v1/people/employees/{employee_id}/dependants/{dependant_id}', {
        params: { path: { employee_id: id, dependant_id: dependantId } },
      }),
    ),
  listQualifications: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/qualifications', employee(id)),
  saveQualification: (client: ApiClient, id: string, qualificationId: string | null, body: QualificationInput) =>
    qualificationId
      ? client.PUT('/v1/people/employees/{employee_id}/qualifications/{qualification_id}', {
          params: { path: { employee_id: id, qualification_id: qualificationId } },
          body,
        })
      : client.POST('/v1/people/employees/{employee_id}/qualifications', { ...employee(id), body }),
  deleteQualification: (client: ApiClient, id: string, qualificationId: string) =>
    withoutBody(
      client.DELETE('/v1/people/employees/{employee_id}/qualifications/{qualification_id}', {
        params: { path: { employee_id: id, qualification_id: qualificationId } },
      }),
    ),
};
