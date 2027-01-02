import type { ApiClient, Schemas } from '@datropix/api-client';
import { type CallOutcome, type ClientResult, NETWORK_FAILURE, failureFromResponse } from '@/lib/apiResult';
import type { LateLeaveQuery } from './lateLeave/lateLeaveModel';
import type { OutsidePaymentInput, OutsidePaymentTakeBackInput } from './outsidePayments/outsidePaymentsModel';
import type { TransferInput, TransferPaid, TransfersQuery } from './payments/transfers/transfersModel';
import type { SalaryCarryInput, SalaryPaymentInput, SalaryPaymentUndoInput, SalaryReceiptInput } from './payments/paymentsModel';
import type {
  CompanyEntryNamePatch,
  CourtDecisionInput,
  EmployeePay,
  EntryKind,
  EntryNameJoinInput,
  EntrySource,
  FormulaCheckInput,
  InsurancePeopleQuery,
  PayComponent,
  PayComponentInput,
  AttendanceItem,
  AttendanceItemInput,
  AttendanceItemSample,
  PayItemInput,
  PayItemKind,
  PayItemPatch,
  PayItemSettingInput,
  PayrollRun,
  PayrollRunInput,
  PayrollRunPage,
  PayrollSkipItems,
  Payslip,
  PayslipCorrectionCancelReason,
  PayslipCorrectionDraft,
  PayslipCorrectionInput,
  PayslipPage,
  RunComparison,
  RunEntriesInput,
  RunEntry,
  RunEntryInput,
  RunEntryList,
  RunEntryUpdate,
  RunStatus,
  RunTableInput,
  TicketCostInput,
  TicketPolicyInput,
  HourPolicyEmployeeQuery,
  HourPolicyInput,
  HourPolicyUpdate,
  TripCandidateQuery,
  TripPolicyInput,
  TripPolicyUpdate,
  WpsFile,
  WpsFileInput,
} from './payrollTypes';
import { REOPEN_ACTION, RUN_ENTITY } from './reopen/reopenModel';
import type { OpenDifferencesQuery, OpenSalariesQuery } from './waiting/waitingModel';

type WageType = Schemas['WageType'];

type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown };

/**
 * The generated client seen through the DRAFT payroll paths (W1): the same client instance (base
 * URL, session cookie, CSRF header, request id) — only the path typing waits for the payroll block
 * in `contracts/openapi.yaml`. When it lands, this cast goes and the calls below type-check as is.
 */
interface DraftClient {
  GET<T>(path: string, init?: Init): Promise<ClientResult<T>>;
  POST<T>(path: string, init?: Init): Promise<ClientResult<T>>;
  PATCH<T>(path: string, init?: Init): Promise<ClientResult<T>>;
  DELETE<T>(path: string, init?: Init): Promise<ClientResult<T>>;
}

const draft = (client: ApiClient) => client as unknown as DraftClient;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** A DELETE answers 204 with no body: the outcome is read from the status only. */
export async function callDelete(run: () => Promise<ClientResult<unknown>>): Promise<CallOutcome<null>> {
  try {
    const result = await run();
    return result.response.ok ? { ok: true, data: null } : { ok: false, failure: failureFromResponse(result.response, result.error) };
  } catch {
    return { ok: false, failure: NETWORK_FAILURE };
  }
}

export const PAYROLL_PAGE_SIZE = 50;
/** The largest page the API allows (exports and the run table read every page with it). */
export const PAYROLL_MAX_PAGE = 200;

const run = (runId: string) => ({ path: { run_id: runId } });
const ofPayslip = (runId: string, employeeId: string) => ({ path: { run_id: runId, employee_id: employeeId } });
/** The contract types binary content as `string`; the browser sends the bytes themselves. */
const excelBody = (content: ArrayBuffer) => ({
  headers: { 'Content-Type': 'application/octet-stream' },
  body: content as unknown as string,
  bodySerializer: (body: unknown) => body as BodyInit,
});

/** Every payroll call (PROTOCOL §4: the generated client only). */
export const payrollApi = {
  employeePay: (client: ApiClient, employeeId: string) =>
    draft(client).GET<EmployeePay>('/v1/payroll/employees/{employee_id}/pay', {
      params: { path: { employee_id: employeeId } },
    }),
  /** No `year` = the newest year with data (the server decides). */
  payHistory: (client: ApiClient, employeeId: string, year?: number) =>
    client.GET('/v1/payroll/employees/{employee_id}/pay-history', {
      params: { path: { employee_id: employeeId }, query: { year } },
    }),
  payslipPdf: (client: ApiClient, runId: string, employeeId: string, language: 'AR' | 'EN') =>
    client.GET('/v1/payroll/runs/{run_id}/payslips/{employee_id}/pdf', {
      params: { path: { run_id: runId, employee_id: employeeId }, query: { language } },
      parseAs: 'blob',
    }),
  /** The payslips of chosen employees, or of the whole run without `employee_ids`, as one PDF (T-0198). */
  payslipsPdf: (client: ApiClient, runId: string, body: { employee_ids?: string[]; language: 'AR' | 'EN' }) =>
    client.POST('/v1/payroll/runs/{run_id}/payslips/pdf', { params: { path: { run_id: runId } }, body, parseAs: 'blob' }),
  /** The people and columns of the table on screen as Excel; every amount in it is read by the server (T-0201). */
  runTable: (client: ApiClient, runId: string, body: RunTableInput) =>
    client.POST('/v1/payroll/runs/{run_id}/table/xlsx', { params: { path: { run_id: runId } }, body, parseAs: 'blob' }),
  /** The same table as a PDF (T-0280 S5). */
  runTablePdf: (client: ApiClient, runId: string, body: RunTableInput) =>
    client.POST('/v1/payroll/runs/{run_id}/table/pdf', { params: { path: { run_id: runId } }, body, parseAs: 'blob' }),
  /** What the payroll team wrote about one person in this run (T-0280 S5). */
  runNotes: (client: ApiClient, runId: string, employeeId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/employees/{employee_id}/notes', { params: ofPayslip(runId, employeeId) }),
  addRunNote: (client: ApiClient, runId: string, employeeId: string, body: Schemas['PayrollRunNoteInput']) =>
    client.POST('/v1/payroll/runs/{run_id}/employees/{employee_id}/notes', { params: ofPayslip(runId, employeeId), body }),
  changeRunNote: (client: ApiClient, runId: string, employeeId: string, noteId: string, body: Schemas['PayrollRunNotePatch']) =>
    client.PATCH('/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}', { params: { path: { run_id: runId, employee_id: employeeId, note_id: noteId } }, body }),
  deleteRunNote: (client: ApiClient, runId: string, employeeId: string, noteId: string, version: number) =>
    client.DELETE('/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}', { params: { path: { run_id: runId, employee_id: employeeId, note_id: noteId }, query: { expected_version: version } } }),
  /** Every note of the run, but those on the reader himself. */
  runNotesXlsx: (client: ApiClient, runId: string, language: 'AR' | 'EN') =>
    client.GET('/v1/payroll/runs/{run_id}/notes/xlsx', { params: { path: { run_id: runId }, query: { language } }, parseAs: 'blob' }),
  runNotesPdf: (client: ApiClient, runId: string, language: 'AR' | 'EN') =>
    client.GET('/v1/payroll/runs/{run_id}/notes/pdf', { params: { path: { run_id: runId }, query: { language } }, parseAs: 'blob' }),
  addComponent: (client: ApiClient, employeeId: string, body: PayComponentInput) =>
    draft(client).POST<PayComponent>('/v1/payroll/employees/{employee_id}/pay', {
      params: { path: { employee_id: employeeId } },
      body,
    }),
  deleteComponent: (client: ApiClient, componentId: string) =>
    draft(client).DELETE<unknown>('/v1/payroll/pay-components/{component_id}', {
      params: { path: { component_id: componentId } },
    }),
  listRuns: (
    client: ApiClient,
    query: { legal_entity_id?: string; /** Only the runs of this pay group (T-0250 S1). */ pay_group_id?: string; month?: string; status?: RunStatus; limit?: number; cursor?: string } = {},
  ) =>
    draft(client).GET<PayrollRunPage>('/v1/payroll/runs', {
      params: { query: compact({ limit: PAYROLL_PAGE_SIZE, ...query }) },
    }),
  createRun: (client: ApiClient, body: PayrollRunInput) => draft(client).POST<PayrollRun>('/v1/payroll/runs', { body }),
  /** A DRAFT trial run (T-0244 S9): only before the legal entity's first lock (409 LIVE_RUN_LOCKED). */
  createTrialRun: (client: ApiClient, body: PayrollRunInput) => draft(client).POST<PayrollRun>('/v1/payroll/trial-runs', { body }),
  /** The run summary as a PDF, without names (T-0244 S9, payroll.run.export); audited by the server. */
  summaryPdf: (client: ApiClient, runId: string, language: 'AR' | 'EN') =>
    client.GET('/v1/payroll/runs/{run_id}/summary/pdf', { params: { path: { run_id: runId }, query: { language } }, parseAs: 'blob' }),
  getRun: (client: ApiClient, runId: string) => draft(client).GET<PayrollRun>('/v1/payroll/runs/{run_id}', { params: run(runId) }),
  /** What {@link payrollApi.deleteRun} would do now; nothing is changed. */
  previewRunDeletion: (client: ApiClient, runId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/deletion', { params: run(runId) }),
  /** Only a run that was never sent for approval. */
  deleteRun: (client: ApiClient, runId: string) => client.DELETE('/v1/payroll/runs/{run_id}', { params: run(runId) }),
  /** `acceptUnconfirmed`: the mark of exactly the people of open sheets who are paid without attendance (T-0288). Without it an earlier yes is taken back. */
  calculate: (client: ApiClient, runId: string, acceptUnconfirmed?: string) =>
    draft(client).POST<PayrollRun>('/v1/payroll/runs/{run_id}/calculate', {
      params: { path: { run_id: runId }, query: acceptUnconfirmed ? { accept_unconfirmed: acceptUnconfirmed } : {} },
    }),
  /** A LOCKED run back to CALCULATED, by `payroll.run.reopen` with a reason (T-0244 S2). */
  reopen: (client: ApiClient, runId: string, body: Schemas['PayrollRunReopenInput']) =>
    draft(client).POST<PayrollRun>('/v1/payroll/runs/{run_id}/reopen', { params: run(runId), body }),
  /** The month gets no salary run: a DRAFT / CALCULATED run never sent, by `payroll.run.manage` with a reason (T-0244 S5). */
  skip: (client: ApiClient, runId: string, body: Schemas['PayrollRunSkipInput']) =>
    draft(client).POST<{ run: PayrollRun; released: PayrollSkipItems }>('/v1/payroll/runs/{run_id}/skip', { params: run(runId), body }),
  /** What skipping gives back: a preview for an open run (nothing changes), the stored list for a skipped one. */
  skipItems: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/skip-items', { params: run(runId) }),
  /** HR closes one item a skip gave back: settled outside this system, or cancelled. */
  closeSkipItem: (client: ApiClient, runId: string, itemId: string, body: Schemas['PayrollSkipItemCloseInput']) =>
    client.POST('/v1/payroll/runs/{run_id}/skip-items/{item_id}/close', { params: { path: { run_id: runId, item_id: itemId } }, body }),
  /** The skip taken back: the run is DRAFT again (T-0244 S5). */
  unskip: (client: ApiClient, runId: string) => draft(client).POST<PayrollRun>('/v1/payroll/runs/{run_id}/unskip', { params: run(runId) }),
  /** The payslips of a locked version as they were when reopening number `reopenCount` took it apart. */
  reopenedPayslips: (client: ApiClient, runId: string, reopenCount: number, cursor?: string) =>
    client.GET('/v1/payroll/runs/{run_id}/reopened-payslips', {
      params: { path: { run_id: runId }, query: { reopen_count: reopenCount, limit: PAYROLL_MAX_PAGE, ...(cursor ? { cursor } : {}) } },
    }),
  /** The audit entries of the reopenings of a run (`platform.audit.read`): who did it, when, and the reason. */
  reopenEvents: (client: ApiClient, runId: string, cursor?: string) =>
    client.GET('/v1/audit/events', {
      params: { query: { entity_type: RUN_ENTITY, entity_id: runId, action: REOPEN_ACTION, limit: PAYROLL_MAX_PAGE, ...(cursor ? { cursor } : {}) } },
    }),
  /**
   * Marks the run reviewed AND sends it to the approvals engine (one step on the server). `acceptRepeats` = the
   * mark (`repeats_check`) of the list of people that was on the screen and found right (T-0149, q529-3).
   * The synchronous form (200, the run): the queued form (202) is not used yet (T-0244 S4).
   */
  review: (client: ApiClient, runId: string, { repeats, unconfirmed }: { repeats?: string; /** The mark the run was calculated with (T-0288). */ unconfirmed?: string } = {}) =>
    draft(client).POST<PayrollRun>('/v1/payroll/runs/{run_id}/review', {
      params: { path: { run_id: runId }, query: { ...(repeats ? { accept_repeats: repeats } : {}), ...(unconfirmed ? { accept_unconfirmed: unconfirmed } : {}) } },
    }),
  /** Where the run takes attendance from, and what its sheet pays by itself (T-0149). */
  attendance: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/attendance', { params: { path: { run_id: runId } } }),
  /** Tells whoever can confirm the open sheet that payroll waits for it; once a day (T-0278, payroll.run.manage). */
  remindAttendance: (client: ApiClient, runId: string) =>
    client.POST('/v1/payroll/runs/{run_id}/attendance/remind', { params: { path: { run_id: runId } } }),
  /** Whom the law does not let this calculated run treat as it does; empty = it can be sent (T-0229). */
  sendingStops: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/sending-stops', { params: { path: { run_id: runId } } }),
  /** The date of his written consent to exactly this difference; null takes a wrong record back. */
  differenceConsent: (client: ApiClient, runId: string, body: Schemas['PayrollDifferenceConsentInput']) =>
    client.POST('/v1/payroll/runs/{run_id}/attendance-differences/consent', { params: { path: { run_id: runId } }, body }),
  courtDecisions: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/court-decisions', { params: { path: { employee_id: employeeId } } }),
  addCourtDecision: (client: ApiClient, employeeId: string, body: CourtDecisionInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/court-decisions', { params: { path: { employee_id: employeeId } }, body }),
  endCourtDecision: (client: ApiClient, decisionId: string) =>
    client.POST('/v1/payroll/court-decisions/{decision_id}/end', { params: { path: { decision_id: decisionId } } }),
  lock: (client: ApiClient, runId: string) =>
    draft(client).POST<PayrollRun>('/v1/payroll/runs/{run_id}/lock', { params: run(runId) }),
  listEntries: (client: ApiClient, runId: string) =>
    draft(client).GET<RunEntryList>('/v1/payroll/runs/{run_id}/entries', { params: run(runId) }),
  /** `source` only says in the audit row where it was typed (T-0244 S3); the server never decides by it. */
  addEntry: (client: ApiClient, runId: string, body: RunEntryInput, source: EntrySource = 'ENTRY_LIST') =>
    draft(client).POST<RunEntry>('/v1/payroll/runs/{run_id}/entries', { params: { ...run(runId), query: { source } }, body }),
  addEntries: (client: ApiClient, runId: string, body: RunEntriesInput) =>
    draft(client).POST<RunEntryList>('/v1/payroll/runs/{run_id}/entries/bulk', { params: run(runId), body }),
  /** One Excel file with entries of many employees (T-0170): the same file goes to the next three calls. */
  entryFileTemplate: (client: ApiClient, runId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/entries-excel/template', { params: run(runId), parseAs: 'blob' }),
  checkEntryFile: (client: ApiClient, runId: string, content: ArrayBuffer) =>
    client.POST('/v1/payroll/runs/{run_id}/entries-excel/check', { params: run(runId), ...excelBody(content) }),
  /** `check` = the answer of the check that was shown: exactly its READY rows are saved, or none. */
  saveEntryFile: (client: ApiClient, runId: string, check: string, content: ArrayBuffer) =>
    client.POST('/v1/payroll/runs/{run_id}/entries-excel', { params: { ...run(runId), query: { check } }, ...excelBody(content) }),
  refusedEntryRows: (client: ApiClient, runId: string, content: ArrayBuffer) =>
    client.POST('/v1/payroll/runs/{run_id}/entries-excel/refused', { params: run(runId), parseAs: 'blob', ...excelBody(content) }),
  /** The refused rows of the last saved file, while the run is open (T-0280 S5). */
  refusedRowsOfLastFile: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/entries-excel/refused', { params: run(runId) }),
  /** The names to offer for an addition or a deduction; `q` = the letters typed so far. */
  /** `payGroupId`: how each addition is paid there (T-0280 S3f); without it as the company states it. */
  entryNames: (client: ApiClient, kind: EntryKind, q: string, payGroupId?: string) =>
    client.GET('/v1/payroll/entry-names', { params: { query: compact({ kind, q, pay_group_id: payGroupId }) } }),
  /** The names this company made, the stopped ones too (T-0170). */
  companyNames: (client: ApiClient) => client.GET('/v1/payroll/company-entry-names'),
  updateCompanyName: (client: ApiClient, code: string, body: CompanyEntryNamePatch) =>
    client.PATCH('/v1/payroll/company-entry-names/{code}', { params: { path: { code } }, body }),
  /** The pay items of one kind, those that are off too, and whether the caller may change them (T-0280 S2). */
  /** With a pay group each item says how it stands there (`pay_group_setting`). */
  payItems: (client: ApiClient, kind: PayItemKind, payGroupId?: string) => client.GET('/v1/payroll/pay-items', { params: { query: { kind, pay_group_id: payGroupId || undefined } } }),
  createPayItem: (client: ApiClient, body: PayItemInput) => client.POST('/v1/payroll/pay-items', { body }),
  updatePayItem: (client: ApiClient, kind: PayItemKind, code: string, body: PayItemPatch) =>
    client.PATCH('/v1/payroll/pay-items/{kind}/{code}', { params: { path: { kind, code } }, body }),
  /** Only an item that nobody ever used; a ready one waits in `removed_items` of the list. */
  deletePayItem: (client: ApiClient, kind: PayItemKind, code: string, expectedVersion: number) =>
    client.DELETE('/v1/payroll/pay-items/{kind}/{code}', { params: { path: { kind, code }, query: { expected_version: expectedVersion } } }),
  /** Puts a ready item back that was deleted. */
  restorePayItem: (client: ApiClient, kind: PayItemKind, code: string) => client.POST('/v1/payroll/pay-items/{kind}/{code}/restore', { params: { path: { kind, code } } }),
  /** How the item is set for the company, or for one pay group (T-0280 S3). Reading needs `payroll.run.read`. */
  payItemSetting: (client: ApiClient, kind: PayItemKind, code: string, payGroupId: string | null) =>
    client.GET('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind, code }, query: { pay_group_id: payGroupId ?? undefined } } }),
  /** Replaces what the company, or the pay group, states: what is left out is taken from above. */
  setPayItemSetting: (client: ApiClient, kind: PayItemKind, code: string, payGroupId: string | null, body: PayItemSettingInput) =>
    client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind, code }, query: { pay_group_id: payGroupId ?? undefined } }, body }),
  /** What a formula of this item may name, and how long it may be. */
  formulaWords: (client: ApiClient, kind: PayItemKind, code: string) => client.GET('/v1/payroll/pay-items/{kind}/{code}/formula-variables', { params: { path: { kind, code } } }),
  /** What is wrong with a formula, without saving it. */
  checkFormula: (client: ApiClient, kind: PayItemKind, code: string, body: FormulaCheckInput) =>
    client.POST('/v1/payroll/pay-items/{kind}/{code}/formula-check', { params: { path: { kind, code } }, body }),
  /** The deductions attendance and leave work out, as they are for the company or one pay group (T-0280 S3d). Needs `payroll.run.read`. */
  attendanceItems: (client: ApiClient, payGroupId: string | null) => client.GET('/v1/payroll/attendance-items', { params: { query: { pay_group_id: payGroupId ?? undefined } } }),
  /** Replaces what the company, or the pay group, states about one of them. */
  setAttendanceItem: (client: ApiClient, code: string, payGroupId: string | null, body: AttendanceItemInput) =>
    client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code }, query: { pay_group_id: payGroupId ?? undefined } }, body }),
  /** What is wrong with a base, or with a whole formula of overtime, without saving it; with `sample` also what the line would be for these amounts. */
  checkAttendanceBase: (client: ApiClient, code: string, written: ({ base: AttendanceItem['base'] } | { formula: AttendanceItem['base'] }) & { sample?: AttendanceItemSample }) =>
    client.POST('/v1/payroll/attendance-items/{code}/base-check', { params: { path: { code } }, body: written }),
  /** The annual ticket policy with the cost per nationality (T-0282). */
  ticketPolicy: (client: ApiClient) => client.GET('/v1/payroll/ticket-policy'),
  setTicketPolicy: (client: ApiClient, body: TicketPolicyInput) => client.PUT('/v1/payroll/ticket-policy', { body }),
  /** `amount: null` empties the cost: the contract says so from the server part of this change on (T-0290, migration 0192). */
  setTicketCost: (client: ApiClient, nationality: string, body: Omit<TicketCostInput, 'amount'> & { amount: number | null }) =>
    client.PUT('/v1/payroll/ticket-policy/costs/{nationality}', { params: { path: { nationality } }, body: body as TicketCostInput }),
  /** The hour rate policies by hours (T-0285). */
  hourPolicies: (client: ApiClient) => client.GET('/v1/payroll/hour-policies'),
  addHourPolicy: (client: ApiClient, body: HourPolicyInput) => client.POST('/v1/payroll/hour-policies', { body }),
  replaceHourPolicy: (client: ApiClient, policyId: string, body: HourPolicyUpdate) =>
    client.PUT('/v1/payroll/hour-policies/{policy_id}', { params: { path: { policy_id: policyId } }, body }),
  deleteHourPolicy: (client: ApiClient, policyId: string, expectedVersion: number) =>
    client.DELETE('/v1/payroll/hour-policies/{policy_id}', { params: { path: { policy_id: policyId }, query: { expected_version: expectedVersion } } }),
  /** Everybody active with the policy he was placed in, or with `policy_id` who was placed in that one. */
  hourPolicyEmployees: (client: ApiClient, query: HourPolicyEmployeeQuery) => client.GET('/v1/payroll/hour-policies/employees', { params: { query } }),
  /** Who is paid, with what social insurance takes of him in the month his pay group runs next (T-0291 S-B). */
  insurancePeople: (client: ApiClient, query: InsurancePeopleQuery) => client.GET('/v1/payroll/insurance/people', { params: { query } }),
  /** Everybody who matches, as Excel. */
  insurancePeopleXlsx: (client: ApiClient, query: Omit<InsurancePeopleQuery, 'limit' | 'cursor'>) =>
    client.GET('/v1/payroll/insurance/people/export', { params: { query }, parseAs: 'blob' }),
  /** The business trip policies with their destinations and how many employees each has (T-0283). */
  tripPolicies: (client: ApiClient) => client.GET('/v1/payroll/trip-policies'),
  /** One of them, with the names of its employees. */
  tripPolicy: (client: ApiClient, policyId: string) => client.GET('/v1/payroll/trip-policies/{policy_id}', { params: { path: { policy_id: policyId } } }),
  addTripPolicy: (client: ApiClient, body: TripPolicyInput) => client.POST('/v1/payroll/trip-policies', { body }),
  /** The whole policy: what is not sent is removed. */
  replaceTripPolicy: (client: ApiClient, policyId: string, body: TripPolicyUpdate) =>
    client.PUT('/v1/payroll/trip-policies/{policy_id}', { params: { path: { policy_id: policyId } }, body }),
  deleteTripPolicy: (client: ApiClient, policyId: string, expectedVersion: number) =>
    client.DELETE('/v1/payroll/trip-policies/{policy_id}', { params: { path: { policy_id: policyId }, query: { expected_version: expectedVersion } } }),
  /** Who can be chosen for a trip policy, and who has another one. */
  tripCandidates: (client: ApiClient, query: TripCandidateQuery) => client.GET('/v1/payroll/trip-policies/candidates', { params: { query } }),
  tripCities: (client: ApiClient) => client.GET('/v1/payroll/trip-cities'),
  addTripCity: (client: ApiClient, name: string) => client.POST('/v1/payroll/trip-cities', { body: { name } }),
  /** What joining `code` into `into` would do now; its `check` goes back with {@link joinNames}. */
  previewNameJoin: (client: ApiClient, code: string, into: string) =>
    client.GET('/v1/payroll/company-entry-names/{code}/join', { params: { path: { code }, query: { into } } }),
  joinNames: (client: ApiClient, code: string, body: EntryNameJoinInput) =>
    client.POST('/v1/payroll/company-entry-names/{code}/join', { params: { path: { code } }, body }),
  /** One column per item that occurs in the run, with its printed name. */
  columns: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/columns', { params: run(runId) }),
  updateEntry: (client: ApiClient, runId: string, entryId: string, body: RunEntryUpdate, source: EntrySource = 'ENTRY_LIST') =>
    draft(client).PATCH<RunEntry>('/v1/payroll/runs/{run_id}/entries/{entry_id}', {
      params: { path: { run_id: runId, entry_id: entryId }, query: { source } },
      body,
    }),
  /** `expectedVersion` = the entry's `version` as it was read: one changed since is refused (409 STALE_VERSION). */
  deleteEntry: (client: ApiClient, runId: string, entryId: string, expectedVersion: number, reason: string, source: EntrySource = 'ENTRY_LIST') =>
    client.DELETE('/v1/payroll/runs/{run_id}/entries/{entry_id}', {
      params: { path: { run_id: runId, entry_id: entryId }, query: { expected_version: expectedVersion, source } },
      body: { reason },
    }),
  /** Who added, changed or deleted the amounts entered for one person, and why (T-0278 S3). */
  entryHistory: (client: ApiClient, runId: string, employeeId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/employees/{employee_id}/entry-history', { params: ofPayslip(runId, employeeId) }),
  listPayslips: (client: ApiClient, runId: string, query: { limit?: number; cursor?: string; with_identity?: boolean; with_bank?: boolean; employee_id?: string } = {}) =>
    draft(client).GET<PayslipPage>('/v1/payroll/runs/{run_id}/payslips', {
      params: { ...run(runId), query: compact({ limit: PAYROLL_MAX_PAGE, ...query }) },
    }),
  getPayslip: (client: ApiClient, runId: string, employeeId: string) =>
    draft(client).GET<Payslip>('/v1/payroll/runs/{run_id}/payslips/{employee_id}', {
      params: { path: { run_id: runId, employee_id: employeeId } },
    }),
  /** The raises this run pays first whose closed months are not paid, for whoever approves it (T-0280 S7). */
  unpaidRaises: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/raises-without-past-pay', { params: { path: { run_id: runId } } }),
  /** The months since joining that were locked without somebody, and what is decided about them (T-0280 S7). */
  lateJoiners: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/late-joiners', { params: { path: { run_id: runId } } }),
  decideLateJoiner: (client: ApiClient, runId: string, employeeId: string, body: Schemas['LateJoinerDecisionInput']) =>
    client.POST('/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/decision', { params: ofPayslip(runId, employeeId), body }),
  takeBackLateJoiner: (client: ApiClient, runId: string, employeeId: string, body: Schemas['LateJoinerTakeBackInput']) =>
    client.POST('/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/take-back', { params: ofPayslip(runId, employeeId), body }),
  /** The corrections of one locked payslip, the first one first (T-0203). */
  corrections: (client: ApiClient, runId: string, employeeId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections', { params: ofPayslip(runId, employeeId) }),
  previewCorrection: (client: ApiClient, runId: string, employeeId: string, body: PayslipCorrectionDraft) =>
    client.POST('/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections/preview', { params: ofPayslip(runId, employeeId), body }),
  /** `check` = the one of the preview on screen: exactly that is saved, or nothing. */
  createCorrection: (client: ApiClient, runId: string, employeeId: string, body: PayslipCorrectionInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections', { params: ofPayslip(runId, employeeId), body }),
  /** Every correction of the company that locked runs have not settled in full. */
  openCorrections: (client: ApiClient) => client.GET('/v1/payroll/payslip-corrections'),
  closeCorrection: (client: ApiClient, id: string, reason: PayslipCorrectionCancelReason) =>
    client.POST('/v1/payroll/payslip-corrections/{correction_id}/cancel', { params: { path: { correction_id: id } }, body: { reason } }),
  correctionPdf: (client: ApiClient, id: string, language: 'AR' | 'EN') =>
    client.GET('/v1/payroll/payslip-corrections/{correction_id}/pdf', { params: { path: { correction_id: id }, query: { language } }, parseAs: 'blob' }),
  /** Costs the server a whole calculation: only when somebody looks (T-0202). */
  monthCheck: (client: ApiClient, query: { legal_entity_id: string; month: string }) =>
    client.GET('/v1/payroll/months/check', { params: { query } }),
  /** Every pay group that is on in one month, on one page (T-0278). */
  /** What was done with a run, the newest first (T-0280). */
  runActivity: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/activity', { params: { path: { run_id: runId } } }),
  /** Whom the next calculation of an open run pays and the last one did not (T-0280). */
  runAddedPeople: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/added-people', { params: { path: { run_id: runId } } }),
  /** The pay group and the run of one employee in each month from `from` to `to` (T-0280). */
  monthsOfEmployee: (client: ApiClient, query: { employee_id: string; from: string; to: string }) => client.GET('/v1/payroll/months/of-employee', { params: { query } }),
  monthOverview: (client: ApiClient, query: { month: string }) => client.GET('/v1/payroll/months/overview', { params: { query } }),
  monthState: (client: ApiClient, query: { legal_entity_id: string; month: string }) =>
    client.GET('/v1/payroll/months/state', { params: { query } }),
  underpaidSickLeave: (client: ApiClient) => client.GET('/v1/payroll/underpaid-sick-leave'),
  /** Locked payslips that took another unpaid leave than is right now (T-0294), and the two answers of HR beside correcting the payslip. */
  lateUnpaidLeave: (client: ApiClient, query: LateLeaveQuery = {}) => client.GET('/v1/payroll/late-unpaid-leave', { params: { query: compact({ limit: PAYROLL_PAGE_SIZE, ...query }) } }),
  leaveLateUnpaidLeave: (client: ApiClient, runId: string, employeeId: string, body: Schemas['LateUnpaidLeaveInput']) =>
    client.PUT('/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left', { params: { path: { run_id: runId, employee_id: employeeId } }, body }),
  takeBackLateUnpaidLeave: (client: ApiClient, runId: string, employeeId: string) =>
    client.DELETE('/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left', { params: { path: { run_id: runId, employee_id: employeeId } } }),
  /** Attendance differences that no locked salary has paid or taken, over all months, the oldest day first (T-0231). */
  openDifferences: (client: ApiClient, query: OpenDifferencesQuery = {}) =>
    client.GET('/v1/payroll/open-differences', { params: { query: compact({ limit: PAYROLL_PAGE_SIZE, ...query }) } }),
  /** Net pay of locked months that the employees do not have yet, the oldest month first (T-0231). */
  openSalaries: (client: ApiClient, query: OpenSalariesQuery = {}) =>
    client.GET('/v1/payroll/open-payments', { params: { query: compact({ limit: PAYROLL_PAGE_SIZE, ...query }) } }),
  comparison: (client: ApiClient, runId: string) =>
    draft(client).GET<RunComparison>('/v1/payroll/runs/{run_id}/comparison', { params: run(runId) }),
  /**
   * POST: every export is audited on the server (the file holds IBANs and identity numbers). No body = everybody, today,
   * wages, Arabic; `options` = the choices of the bank file dialog (T-0244 S9a).
   */
  wpsFile: (client: ApiClient, runId: string, employeeIds?: string[], options?: Omit<WpsFileInput, 'employee_ids'>) => {
    const body: WpsFileInput = { ...(employeeIds ? { employee_ids: employeeIds } : {}), ...options };
    return draft(client).POST<WpsFile>('/v1/payroll/runs/{run_id}/wps-file', {
      params: run(runId),
      ...(Object.keys(body).length > 0 ? { body } : {}),
    });
  },
  /** What Mudad will say of the bank-processed file, before it goes to the bank (T-0244 S9a). Read only. */
  mudadCheck: (client: ApiClient, runId: string, wageType: WageType) =>
    client.GET('/v1/payroll/runs/{run_id}/mudad-check', { params: { path: { run_id: runId }, query: { wage_type: wageType } } }),
  /** Who was paid from a LOCKED run: everybody in one answer (T-0150). Recording sends no money. */
  payments: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/payments', { params: run(runId) }),
  /** The same salaries by way of payment, with the transfers of each (T-0261). */
  paymentBlocks: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/payment-blocks', { params: run(runId) }),
  /** One block as Excel, with its people (`payroll.run.export`). */
  paymentBlockXlsx: (client: ApiClient, runId: string, way: Schemas['SalaryPaymentWay']) =>
    client.GET('/v1/payroll/runs/{run_id}/payment-blocks/export', { params: { path: { run_id: runId }, query: { way } }, parseAs: 'blob' }),
  createTransfer: (client: ApiClient, runId: string, body: TransferInput) => client.POST('/v1/payroll/runs/{run_id}/transfers', { params: run(runId), body }),
  transfers: (client: ApiClient, query: TransfersQuery) => client.GET('/v1/payroll/transfers', { params: { query: compact({ limit: 25, ...query }) } }),
  transfer: (client: ApiClient, id: string) => client.GET('/v1/payroll/transfers/{transfer_id}', { params: { path: { transfer_id: id } } }),
  payTransfer: (client: ApiClient, id: string, body: { expected_version: number; paid: TransferPaid }) =>
    client.POST('/v1/payroll/transfers/{transfer_id}/pay', { params: { path: { transfer_id: id } }, body }),
  cancelTransfer: (client: ApiClient, id: string, body: { expected_version: number; reason: string }) =>
    client.POST('/v1/payroll/transfers/{transfer_id}/cancel', { params: { path: { transfer_id: id } }, body }),
  changeTransferDay: (client: ApiClient, id: string, body: { expected_version: number; planned_on: string | null }) =>
    client.PATCH('/v1/payroll/transfers/{transfer_id}', { params: { path: { transfer_id: id } }, body }),
  outsidePayments: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/outside-payments', { params: run(runId) }),
  recordOutsidePayments: (client: ApiClient, runId: string, body: OutsidePaymentInput) =>
    client.POST('/v1/payroll/runs/{run_id}/outside-payments/record', { params: run(runId), body }),
  takeBackOutsidePayments: (client: ApiClient, runId: string, body: OutsidePaymentTakeBackInput) =>
    client.POST('/v1/payroll/runs/{run_id}/outside-payments/take-back', { params: run(runId), body }),
  recordPayments: (client: ApiClient, runId: string, body: SalaryPaymentInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/record', { params: run(runId), body }),
  undoPayments: (client: ApiClient, runId: string, body: SalaryPaymentUndoInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/undo', { params: run(runId), body }),
  /** The sheet that people signed on one day: their money arrived (T-0150 slice 2). */
  recordReceipt: (client: ApiClient, runId: string, body: SalaryReceiptInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/received', { params: run(runId), body }),
  undoReceipt: (client: ApiClient, runId: string, body: SalaryPaymentUndoInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/received/undo', { params: run(runId), body }),
  /** Unpaid salaries go with the next one, beside its net (T-0150 slice 3). `runId` is always the run where HR stands. */
  carrySalaries: (client: ApiClient, runId: string, body: SalaryCarryInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/carry', { params: run(runId), body }),
  /** Due in its own month again: sent to the run of the salary itself. */
  undoCarry: (client: ApiClient, runId: string, body: SalaryPaymentUndoInput) =>
    client.POST('/v1/payroll/runs/{run_id}/payments/carry/undo', { params: run(runId), body }),
  /** Unpaid salaries of earlier months that go with this run: any status, in none of its totals. */
  carriedSalaries: (client: ApiClient, runId: string) => client.GET('/v1/payroll/runs/{run_id}/carried-salaries', { params: run(runId) }),
  paymentHistory: (client: ApiClient, payslipId: string) =>
    client.GET('/v1/payroll/payslips/{payslip_id}/payment-history', { params: { path: { payslip_id: payslipId } } }),
};
