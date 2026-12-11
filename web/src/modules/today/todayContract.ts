/**
 * DRAFT shapes of the "Today" API (`/v1/today/*`, T-0119) used until the backend adds them to
 * `contracts/openapi.yaml`. Written in the same form as the generated `paths` so `todayApi.ts` goes
 * through the real generated client (same base URL, cookies, CSRF middleware). When the contract lands
 * (T-0119 backend part): regenerate the client, delete this file and import `Schemas[...]` instead.
 */

import type { Schemas } from '@datropix/api-client';

export type CivilDate = string;
export type Timestamp = string;

export interface TodayEmployeeRef {
  employee_id: string;
  employee_code: string;
  employee_full_name_ar: string;
  employee_full_name_en: string;
}

/** Same document types as the people module's contract. */
export type TodayDocumentType = Schemas['ExpiringDocument']['document_type'];

export interface TodayExpiringDocument extends TodayEmployeeRef {
  document_id: string;
  document_type: TodayDocumentType;
  expiry_date: CivilDate;
  /** Days from today (Asia/Riyadh) to the expiry date; negative = already expired. */
  days_left: number;
}

/** The windows the board offers (days from today). */
export const EXPIRY_WINDOWS = [30, 60, 90] as const;
export type ExpiryWindow = (typeof EXPIRY_WINDOWS)[number];

export interface TodayExpiringDocuments {
  as_of: Timestamp;
  /** Counts per window are cumulative (0..30, 0..60, 0..90 days); `expired` is separate. */
  counts: { expired: number; within_30: number; within_60: number; within_90: number };
  /** Expired + expiring within `within_days`, soonest first, at most `limit`. */
  items: TodayExpiringDocument[];
}

export type ContractEndingKind = 'CONTRACT_END' | 'PROBATION_END';

export interface TodayContractEnding extends TodayEmployeeRef {
  contract_id: string;
  kind: ContractEndingKind;
  end_date: CivilDate;
  days_left: number;
}

export interface TodayContractEndings {
  as_of: Timestamp;
  within_days: number;
  items: TodayContractEnding[];
}

export interface TodayPendingApproval {
  request_id: string;
  request_type_code: string;
  request_type_name_ar: string;
  request_type_name_en: string;
  requester_name_ar: string;
  requester_name_en: string;
  /** When the request reached the current user's step. */
  waiting_since: Timestamp;
  /** Waiting past the step's due time (company setting). */
  overdue: boolean;
}

export interface TodayApprovals {
  as_of: Timestamp;
  pending_count: number;
  overdue_count: number;
  /** Overdue first, then oldest first, at most `limit`. */
  items: TodayPendingApproval[];
}

export interface TodayAbsence extends TodayEmployeeRef {
  leave_request_id: string;
  leave_type_name_ar: string;
  leave_type_name_en: string;
  start_date: CivilDate;
  end_date: CivilDate;
}

export interface TodayOnLeave {
  as_of: Timestamp;
  /** On leave today. */
  today: TodayAbsence[];
  /** Starting later this week (Sunday–Saturday, Saudi week), not already in `today`. */
  later_this_week: TodayAbsence[];
}

export interface TodayNewHire extends TodayEmployeeRef {
  hire_date: CivilDate;
  org_unit_name_ar: string | null;
  org_unit_name_en: string | null;
}

export interface TodayNewHires {
  as_of: Timestamp;
  within_days: number;
  items: TodayNewHire[];
}

export interface HeadcountGroup {
  id: string;
  name_ar: string;
  name_en: string;
  count: number;
}

export interface TodayHeadcount {
  as_of: Timestamp;
  /** Active employees. */
  total: number;
  by_legal_entity: HeadcountGroup[];
  by_org_unit: HeadcountGroup[];
}

export type AlertSeverity = 'INFO' | 'WARNING' | 'CRITICAL';
export type AlertLinkKind = 'EMPLOYEE' | 'APPROVAL_REQUEST';

export interface TodayAlert {
  alert_id: string;
  /** Stable machine code, e.g. `DOCUMENT_EXPIRED`, `SYNC_FAILED`. */
  kind: string;
  severity: AlertSeverity;
  title_ar: string;
  title_en: string;
  created_at: Timestamp;
  read_at: Timestamp | null;
  link: { kind: AlertLinkKind; id: string } | null;
}

export interface Page {
  next_cursor: string | null;
  has_more: boolean;
}

export interface TodayAlerts {
  unread_count: number;
  items: TodayAlert[];
  page: Page;
}

export interface ErrorResponse {
  error: {
    code: string;
    message: string;
    request_id: string | null;
    details: Array<{ field: string; code: string }>;
  };
}

type Headers = { [name: string]: unknown };
type Json<T> = { headers: Headers; content: { 'application/json': T } };
type NoParameters = { query?: never; header?: never; path?: never; cookie?: never };
type Get<Query, Body> = {
  parameters: { query?: Query; header?: never; path?: never; cookie?: never };
  requestBody?: never;
  responses: { 200: Json<Body>; default: Json<ErrorResponse> };
};
type AlertPath = { query?: never; header?: never; path: { alert_id: string }; cookie?: never };
type ReadAlert = {
  parameters: AlertPath;
  requestBody?: never;
  responses: { 200: Json<TodayAlert>; default: Json<ErrorResponse> };
};
type DismissAlert = {
  parameters: AlertPath;
  requestBody?: never;
  responses: { 204: { headers: Headers; content?: never }; default: Json<ErrorResponse> };
};
type Unused = {
  put?: never;
  delete?: never;
  options?: never;
  head?: never;
  patch?: never;
  trace?: never;
};
type GetRoute<Operation> = Unused & { parameters: NoParameters; get: Operation; post?: never };
type PostRoute<Operation> = Unused & { parameters: NoParameters; get?: never; post: Operation };

/** The draft paths, in the generated `paths` form. */
export interface TodayPaths {
  '/v1/today/expiring-documents': GetRoute<Get<{ within_days?: ExpiryWindow; limit?: number }, TodayExpiringDocuments>>;
  '/v1/today/contract-endings': GetRoute<Get<{ within_days?: number; limit?: number }, TodayContractEndings>>;
  '/v1/today/approvals': GetRoute<Get<{ limit?: number }, TodayApprovals>>;
  '/v1/today/on-leave': GetRoute<Get<never, TodayOnLeave>>;
  '/v1/today/new-hires': GetRoute<Get<{ within_days?: number; limit?: number }, TodayNewHires>>;
  '/v1/today/headcount': GetRoute<Get<never, TodayHeadcount>>;
  '/v1/today/alerts': GetRoute<Get<{ limit?: number; cursor?: string }, TodayAlerts>>;
  '/v1/today/alerts/{alert_id}/read': PostRoute<ReadAlert>;
  '/v1/today/alerts/{alert_id}/dismiss': PostRoute<DismissAlert>;
}
