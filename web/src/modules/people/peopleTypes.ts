import type { RecordedDate } from '@datropix/date-utils';

/**
 * People (core HR) API shapes — WEB DRAFT of the T-0117 contract (domain-model.md: Employee,
 * IdentityDocument, Contract, EmploymentEvent, OrgUnit / Position). When claude-backend's
 * `contracts/openapi.yaml` lands, these become aliases of `Schemas[...]` and `peopleApi.ts` drops its cast.
 */

export type CivilDate = string;

export type EmployeeStatus = 'ACTIVE' | 'ON_LEAVE' | 'SUSPENDED' | 'TERMINATED';
export const EMPLOYEE_STATUSES: readonly EmployeeStatus[] = ['ACTIVE', 'ON_LEAVE', 'SUSPENDED', 'TERMINATED'];

export type Gender = 'MALE' | 'FEMALE';
export type MaritalStatus = 'SINGLE' | 'MARRIED' | 'DIVORCED' | 'WIDOWED';
export const MARITAL_STATUSES: readonly MaritalStatus[] = ['SINGLE', 'MARRIED', 'DIVORCED', 'WIDOWED'];

/** Saudi national ID (starts with 1) or iqama (starts with 2). */
export type IdType = 'NATIONAL_ID' | 'IQAMA';

export type DocumentType = 'NATIONAL_ID' | 'IQAMA' | 'PASSPORT' | 'BORDER_NO' | 'HEALTH_CERT' | 'DRIVING_LICENSE';

/** A named reference to another record (list rows carry names so they need no extra calls). */
export interface NamedRef {
  id: string;
  name_ar: string;
  name_en: string;
}

export interface PersonRef {
  id: string;
  employee_code: string;
  full_name_ar: string;
  full_name_en: string;
}

export interface PageInfo {
  has_more: boolean;
  next_cursor: string | null;
}

export interface ListOf<T> {
  items: T[];
  page: PageInfo;
}

export interface EmployeeSummary extends PersonRef {
  status: EmployeeStatus;
  hire_date: CivilDate;
  legal_entity: NamedRef;
  org_unit: NamedRef | null;
  position: NamedRef | null;
}

export interface Employee extends EmployeeSummary {
  first_name_ar: string;
  second_name_ar: string | null;
  third_name_ar: string | null;
  family_name_ar: string;
  first_name_en: string;
  second_name_en: string | null;
  third_name_en: string | null;
  family_name_en: string;
  gender: Gender;
  birth_date: RecordedDate | null;
  /** ISO 3166-1 alpha-2, e.g. `SA`. */
  nationality: string;
  marital_status: MaritalStatus | null;
  mobile: string | null;
  work_email: string | null;
  id_type: IdType;
  /** The ID/iqama number is stored encrypted; the API returns only its last 4 digits. */
  id_number_last4: string;
  /** Encrypted; last 4 only. Null when no IBAN is on file. */
  iban_last4: string | null;
  manager: PersonRef | null;
}

/** Create/update body. `id_number` / `iban`: null on update = keep the stored value. */
export interface EmployeeInput {
  employee_code: string;
  first_name_ar: string;
  second_name_ar: string | null;
  third_name_ar: string | null;
  family_name_ar: string;
  first_name_en: string;
  second_name_en: string | null;
  third_name_en: string | null;
  family_name_en: string;
  gender: Gender;
  birth_date: CivilDate | null;
  nationality: string;
  marital_status: MaritalStatus | null;
  mobile: string | null;
  work_email: string | null;
  id_type: IdType;
  id_number: string | null;
  iban: string | null;
  status: EmployeeStatus;
  hire_date: CivilDate;
  legal_entity_id: string;
  org_unit_id: string | null;
  position_id: string | null;
  manager_id: string | null;
}

export interface IdentityDocument {
  id: string;
  type: DocumentType;
  number_last4: string | null;
  issue_date: RecordedDate | null;
  expiry_date: RecordedDate | null;
  issuing_place: string | null;
}

export interface ExpiringDocument {
  document: IdentityDocument;
  employee: PersonRef;
}

export type ContractType = 'FIXED' | 'INDEFINITE';

export interface EmploymentContract {
  id: string;
  type: ContractType;
  start_date: CivilDate;
  end_date: CivilDate | null;
  probation_end: CivilDate | null;
  notice_period_days: number | null;
  weekly_hours: number | null;
  job_title_ar: string | null;
  job_title_en: string | null;
}

export type EventType = 'HIRE' | 'TRANSFER' | 'PROMOTION' | 'SALARY_CHANGE' | 'STATUS_CHANGE' | 'TERMINATION';

export interface EmploymentEvent {
  id: string;
  type: EventType;
  effective_date: CivilDate;
  note_ar: string | null;
  note_en: string | null;
}

export interface OrgUnit extends NamedRef {
  parent_id: string | null;
  legal_entity_id: string | null;
  head: PersonRef | null;
  employee_count: number;
}

export interface Position {
  id: string;
  code: string;
  title_ar: string;
  title_en: string;
  org_unit: NamedRef | null;
  /** Saudi Standard Classification of Occupations code. */
  ssco_code: string | null;
  status: 'ACTIVE' | 'INACTIVE';
  employee_count: number;
}

export interface EmployeeListQuery {
  q?: string;
  legal_entity_id?: string;
  org_unit_id?: string;
  status?: EmployeeStatus;
  manager_id?: string;
  limit?: number;
  cursor?: string;
}
