import type { Schemas } from '@datropix/api-client';

/** People (core HR) shapes — the T-0117 contract (`contracts/openapi.yaml`, generated client). */
export type Employee = Schemas['Employee'];
export type EmployeeInput = Schemas['EmployeeInput'];
export type EmployeeSummary = Schemas['EmployeeSummary'];
export type EmployeeStatus = Schemas['EmployeeStatus'];
export type Gender = Schemas['Gender'];
export type IdentityDocument = Schemas['IdentityDocument'];
export type DocumentType = Schemas['DocumentType'];
export type ExpiringDocument = Schemas['ExpiringDocument'];
export type Contract = Schemas['Contract'];
export type EmploymentEvent = Schemas['EmploymentEvent'];
export type EmploymentEventType = Schemas['EmploymentEventType'];
export type OrgUnit = Schemas['OrgUnit'];
export type Position = Schemas['Position'];
export type DeactivateInput = Schemas['DeactivateInput'];
export type IdentityDocumentInput = Schemas['IdentityDocumentInput'];
export type ContractInput = Schemas['ContractInput'];
export type ContractType = Schemas['ContractType'];
/** T-0244 S8: full or part time, and the hours warning the server works out from the legal entity's usual day. */
export type EmploymentKind = Schemas['EmploymentKind'];
export type HoursWarning = Schemas['HoursWarning'];
export type OrgUnitInput = Schemas['OrgUnitInput'];
/** T-0171: the head of an org unit, and why a unit's own head cannot approve. */
export type OrgUnitHead = Schemas['OrgUnitHead'];
export type OrgUnitHeadInput = Schemas['OrgUnitHeadInput'];
export type OrgUnitHeadIssue = Schemas['OrgUnitHeadIssue'];
export type OrgUnitWithoutHead = Schemas['OrgUnitWithoutHead'];
export type PositionInput = Schemas['PositionInput'];

export const EMPLOYEE_STATUSES: readonly EmployeeStatus[] = ['ACTIVE', 'INACTIVE'];

/** The form's choice of the Saudi identity number: national ID (starts with 1) or iqama (starts with 2). */
export type IdType = 'NATIONAL_ID' | 'IQAMA';
