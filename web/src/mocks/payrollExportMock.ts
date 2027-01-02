import type { Schemas } from '@datropix/api-client';
import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import type { PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import { fileMade, liveTransferOf, slipsIn, transfersOf } from './transfersMock';
import type { PayrollDb } from './payrollHandlers';
import { accountComplete, storedDetails } from './payrollDetailsMock';

type SkipReason = Schemas['SkipReason'];
type WageType = Schemas['WageType'];
type FindingCode = Schemas['MudadFindingCode'];
type Level = Schemas['MudadLevel'];
type Finding = Schemas['MudadFinding'];

/** The header facts of a legal entity the bank file reads (`tenancy::legal_entities::payroll_header`). */
export interface BankHeader {
  payroll_bank_sarie_id: string | null;
  bank_establishment_id: string | null;
  mhrsd_establishment_no: string | null;
  /** Last 4 of the entity's payroll IBAN (`PUT …/payroll-iban`, #818); none = the ESTABLISHMENT_ACCOUNT gap. */
  payroll_iban_last4?: string | null;
}

/** What the export mock keeps beside the payroll db (T-0244 S9a). */
export interface ExportMock {
  /** Legal entity id → its header facts; an entity not listed has the payroll bank only. */
  headers: Map<string, BankHeader>;
  /** A locked run of another legal entity paid him this month (PAID_TWICE). */
  paidElsewhere: Set<string>;
  /** His last paid month is older than the previous one (OVER_30_DAYS_SINCE_LAST_WAGE). */
  gap: Set<string>;
}

const MOCKS = new WeakMap<PayrollDb, ExportMock>();

export function exportMock(db: PayrollDb): ExportMock {
  let mock = MOCKS.get(db);
  if (!mock) {
    mock = { headers: new Map(), paidElsewhere: new Set(), gap: new Set() };
    MOCKS.set(db, mock);
  }
  return mock;
}

const DEFAULT_HEADER: BankHeader = { payroll_bank_sarie_id: 'RJHI', bank_establishment_id: null, mhrsd_establishment_no: null };

const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: code, request_id: 'mock', details } }, { status });

/** `wps::split`: the parts of the net as the file carries them; SETTLEMENTS moves the basic into "other". */
export function splitOf(slip: Payslip, wageType: WageType) {
  const parts = { basic: 0, housing: 0, other: 0, deductions: 0 };
  for (const line of slip.lines) {
    if (line.kind === 'EARNING' && line.code === 'BASIC') parts.basic += line.amount;
    else if (line.kind === 'EARNING' && line.code === 'HOUSING') parts.housing += line.amount;
    else if (line.kind === 'EARNING') parts.other += line.amount;
    else if (line.kind === 'DEDUCTION') parts.deductions += line.amount;
  }
  if (wageType === 'SETTLEMENTS') {
    parts.other += parts.basic;
    parts.basic = 0;
  }
  return { ...parts, earnings: parts.basic + parts.housing + parts.other, net: parts.basic + parts.housing + parts.other - parts.deductions };
}

export interface ExportHelpers {
  findRun: (id: string) => PayrollRun | undefined;
  /** Recorded as paid already (T-0150). */
  paid: (run: PayrollRun, slip: Payslip) => boolean;
  /** Goes with a later salary that is not locked yet (T-0150 slice 3). */
  later: (run: PayrollRun, slip: Payslip) => boolean;
  /** Stamps the export on the run (`wps_exported_at`). */
  stamp: (run: PayrollRun) => void;
}

/** Why the bank file leaves him out, in the server's order (`wps::rows_of`), or null when he is in it. */
export function skipReasonOf(db: PayrollDb, run: PayrollRun, slip: Payslip, wageType: WageType, helpers: ExportHelpers, ofTransfer = false): SkipReason | null {
  if (helpers.paid(run, slip)) return 'ALREADY_PAID';
  if (helpers.later(run, slip)) return 'WITH_LATER_SALARY';
  if (!ofTransfer && liveTransferOf(db, slip)?.state === 'PREPARED') return 'IN_TRANSFER';
  if (slip.net_amount <= 0) return 'NET_NOT_POSITIVE';
  const destination = storedDetails(db.people, slip.employee_id).salary_destination;
  if (destination === 'CASH') return 'CASH';
  if (!accountComplete(db.people, slip.employee_id)) return destination === 'BANK_ACCOUNT_KSA' ? 'NO_IBAN' : 'MISSING_ACCOUNT';
  const employee = db.people.employees.find((one) => one.id === slip.employee_id);
  if (!employee?.national_id && !employee?.iqama_number) return 'NO_ID_NUMBER';
  if (splitOf(slip, wageType).net !== slip.net_amount) return 'SPLIT_MISMATCH';
  return null;
}

const CODES: readonly FindingCode[] = [
  'NOT_SPLIT',
  'DEDUCTIONS_OVER_HALF',
  'BASIC_ABOVE_GOSI_WAGE',
  'BASIC_BELOW_HALF_GOSI_WAGE',
  'GOSI_WAGE_UNKNOWN',
  'NOT_IN_FILE',
  'PAID_TWICE',
  'OVER_30_DAYS_SINCE_LAST_WAGE',
  'CASH_NOT_EXEMPT',
];

/** `MudadFindingCode::level`. */
export function levelOf(code: FindingCode): Level {
  switch (code) {
    case 'NOT_SPLIT':
    case 'CASH_NOT_EXEMPT':
      return 'ERROR';
    case 'BASIC_ABOVE_GOSI_WAGE':
    case 'BASIC_BELOW_HALF_GOSI_WAGE':
    case 'NOT_IN_FILE':
      return 'VIOLATION';
    case 'GOSI_WAGE_UNKNOWN':
      return 'UNCHECKED';
    default:
      return 'ALERT';
  }
}

/** Full Gregorian years at `day`. */
function ageOn(birth: string, day: string): number {
  const years = Number(day.slice(0, 4)) - Number(birth.slice(0, 4));
  return day.slice(5) < birth.slice(5) ? years - 1 : years;
}

/** `mudad::findings_of` for one payslip. */
function findingsOf(db: PayrollDb, run: PayrollRun, slip: Payslip, wageType: WageType, helpers: ExportHelpers) {
  const found: Array<{ code: FindingCode; value: number | null; limit: number | null; skip_reason: SkipReason | null }> = [];
  const add = (code: FindingCode, value: number | null = null, limit: number | null = null, skip_reason: SkipReason | null = null) =>
    found.push({ code, value, limit, skip_reason });
  const reason = skipReasonOf(db, run, slip, wageType, helpers);
  if (reason && reason !== 'SPLIT_MISMATCH') {
    if (reason !== 'ALREADY_PAID') add('NOT_IN_FILE', null, null, reason);
    if (reason === 'CASH' && !db.cashExempt) add('CASH_NOT_EXEMPT');
    return found;
  }
  const parts = splitOf(slip, wageType);
  if (parts.net !== slip.net_amount) add('NOT_SPLIT', slip.net_amount, parts.net);
  if (2 * parts.deductions > parts.earnings) add('DEDUCTIONS_OVER_HALF', parts.deductions, Math.floor(parts.earnings / 2));
  // As `mudad::check` with #818: the +20 % band against the GOSI basic (unchecked without it), the 50 % band against
  // the whole registered wage.
  const facts = storedDetails(db.people, slip.employee_id);
  const gosiTotal = facts.gosi_registered_wage;
  const gosiBasic = gosiTotal === null ? null : facts.gosi_registered_basic;
  if (gosiBasic === null) add('GOSI_WAGE_UNKNOWN');
  else {
    const birth = db.people.employees.find((one) => one.id === slip.employee_id)?.birth_date?.gregorian ?? null;
    const overFifty = birth !== null && ageOn(birth, run.period_end) > 50;
    if (!overFifty && 5 * parts.basic > 6 * gosiBasic && parts.basic > 0) add('BASIC_ABOVE_GOSI_WAGE', parts.basic, Math.floor((gosiBasic * 6) / 5));
  }
  if (gosiTotal !== null && 2 * parts.basic < gosiTotal && parts.basic > 0) add('BASIC_BELOW_HALF_GOSI_WAGE', parts.basic, Math.floor(gosiTotal / 2));
  if (exportMock(db).paidElsewhere.has(slip.employee_id)) add('PAID_TWICE');
  if (exportMock(db).gap.has(slip.employee_id)) add('OVER_30_DAYS_SINCE_LAST_WAGE');
  return found;
}

/** `POST …/wps-file` (Saudi WPS layout, `wps::export`) and `GET …/mudad-check` (`mudad::check`), T-0244 S9a. */
export function createPayrollExportHandlers(db: PayrollDb, helpers: ExportHelpers): RequestHandler[] {
  return [
    http.post('*/v1/payroll/runs/:runId/wps-file', async ({ params, request }) => {
      const text = await request.text();
      const input = (text ? JSON.parse(text) : null) as Schemas['WpsFileInput'] | null;
      const today = todayCivilDate();
      if (input?.value_date && input.value_date < today) return error(400, 'VALIDATION_FAILED', [{ field: 'value_date', code: 'IN_THE_PAST' }]);
      const run = helpers.findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status !== 'LOCKED') return error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
      const ids = input?.employee_ids ?? undefined;
      if (ids && ids.length === 0) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'REQUIRED' }]);
      const transfer = input?.transfer_id ? transfersOf(db).find((one) => one.id === input.transfer_id && one.run_id === run.id) : null;
      if (transfer === undefined) return error(400, 'VALIDATION_FAILED', [{ field: 'transfer_id', code: 'NOT_IN_RUN' }]);
      if (transfer && transfer.state !== 'PREPARED') return error(409, 'CONFLICT', [{ field: 'transfer_id', code: 'NOT_PREPARED' }]);
      // The file made before is made again as it was; another day or kind is another file for the bank.
      const before = transfer?.file_exported_at ? transfer : null;
      const valueDate = input?.value_date ?? before?.file_value_date ?? today;
      const wageType = input?.wage_type ?? before?.file_wage_type ?? 'WAGES';
      if (before && !input?.acknowledge_bank_file && (valueDate !== before.file_value_date || wageType !== before.file_wage_type)) return error(409, 'CONFLICT', [{ field: 'acknowledge_bank_file', code: 'BANK_FILE_EXPORTED' }]);
      const slips = transfer ? slipsIn(transfer) : (db.payslips.get(run.id) ?? []).filter((slip) => !ids || ids.includes(slip.employee_id));
      const reasons = new Map(slips.map((slip) => [slip.employee_id, skipReasonOf(db, run, slip, wageType, helpers, !!transfer)]));
      if (transfer) {
        const out = slips.filter((slip) => reasons.get(slip.employee_id) !== null);
        if (out.length === slips.length) return error(409, 'CONFLICT', out.map((slip) => ({ field: `people[${slip.employee_id}]`, code: reasons.get(slip.employee_id)! })));
        // A second file pays the same people as the first, or is refused.
        if (transfer.file_exported_at && out.length > 0) return error(409, 'CONFLICT', [{ field: 'transfer_id', code: 'BANK_FILE_EXPORTED' }, ...out.map((slip) => ({ field: `people[${slip.employee_id}]`, code: reasons.get(slip.employee_id)! }))]);
        fileMade(transfer, out, { day: valueDate, wageType });
      }
      const included = slips.filter((slip) => reasons.get(slip.employee_id) === null);
      const header = exportMock(db).headers.get(run.legal_entity_id) ?? DEFAULT_HEADER;
      const gaps: Schemas['WpsHeaderGap'][] = [];
      if (!header.payroll_bank_sarie_id) gaps.push('PAYROLL_BANK');
      if (!header.bank_establishment_id) gaps.push('BANK_ESTABLISHMENT_ID');
      if (!header.payroll_iban_last4) gaps.push('ESTABLISHMENT_ACCOUNT');
      if (!header.mhrsd_establishment_no) gaps.push('MHRSD_ESTABLISHMENT_NUMBER');
      const reference = `MOCK${run.month.replace('-', '')}${String(included.length).padStart(4, '0')}`.slice(0, 16);
      const rows = included.map((slip) => [slip.employee_code, sarInputValue(splitOf(slip, wageType).net)].join('\t'));
      const body: Schemas['WpsFile'] = {
        file_name: `WPS_${header.mhrsd_establishment_no ?? 'UNKNOWN'}_${run.month}_${reference}.txt`,
        content_type: 'text/plain',
        content: [`[FILE-REF]\t${reference}`, ...rows].join('\r\n'),
        record_count: included.length,
        total_amount: included.reduce((sum, slip) => sum + slip.net_amount, 0),
        skipped: slips
          .filter((slip) => reasons.get(slip.employee_id) !== null)
          .map((slip) => ({ employee_id: slip.employee_id, employee_code: slip.employee_code, reason: reasons.get(slip.employee_id)! })),
        file_reference: reference,
        wage_type: wageType,
        value_date: valueDate,
        header_gaps: gaps,
      };
      helpers.stamp(run);
      return HttpResponse.json(body, { headers: { 'Cache-Control': 'no-store' } });
    }),
    http.get('*/v1/payroll/runs/:runId/mudad-check', ({ params, request }) => {
      const run = helpers.findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status === 'DRAFT') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      const wageType = (new URL(request.url).searchParams.get('wage_type') as WageType | null) ?? 'WAGES';
      const slips = [...(db.payslips.get(run.id) ?? [])].sort((a, b) => a.employee_code.localeCompare(b.employee_code));
      const findings: Finding[] = [];
      let inFile = 0;
      for (const slip of slips) {
        // A row whose lines do not add up is in the file for Mudad (refused there as NOT_SPLIT).
        const reason = skipReasonOf(db, run, slip, wageType, helpers);
        if (reason === null || reason === 'SPLIT_MISMATCH') inFile += 1;
        for (const one of findingsOf(db, run, slip, wageType, helpers)) {
          findings.push({ employee_id: slip.employee_id, employee_code: slip.employee_code, level: levelOf(one.code), ...one });
        }
      }
      const counts = CODES.map((code) => ({ code, level: levelOf(code), people: new Set(findings.filter((f) => f.code === code).map((f) => f.employee_id)).size })).filter(
        (count) => count.people > 0,
      );
      return HttpResponse.json(
        { run_id: run.id, month: run.month, wage_type: wageType, people_in_file: inFile, findings, counts },
        { headers: { 'Cache-Control': 'no-store' } },
      );
    }),
  ];
}

/** Where his salary goes, as the payroll reads it (`PayslipEmployee.salary_destination`). */
export function paidTo(db: PayrollDb, employeeId: string): Schemas['PaymentDestination'] {
  const destination = storedDetails(db.people, employeeId).salary_destination;
  return destination !== 'CASH' && !accountComplete(db.people, employeeId) ? 'MISSING_ACCOUNT' : destination;
}

const DESTINATIONS: ReadonlyArray<Schemas['PaymentDestination']> = ['BANK_ACCOUNT_KSA', 'PAYROLL_CARD', 'FOREIGN_BANK_ACCOUNT', 'CASH', 'MISSING_ACCOUNT'];
const KINDS: ReadonlyArray<Schemas['EmploymentKind']> = ['FULL_TIME', 'PART_TIME'];

/**
 * The summary's `by_salary_destination` (the four destinations + MISSING_ACCOUNT, fixed order, also with 0 people) and
 * `by_employment_kind` (by the contract that pays the run's last day; FULL_TIME without one), T-0244 S8 `payroll::summary`.
 * Both add up to the people of the run.
 */
export function peopleShares(db: PayrollDb, run: PayrollRun, slips: readonly Payslip[]) {
  const destinationOf = (slip: Payslip) => paidTo(db, slip.employee_id);
  const kindOf = (slip: Payslip): Schemas['EmploymentKind'] => {
    const paying = (db.people.contracts.get(slip.employee_id) ?? []).find(
      (contract) => contract.start_date <= run.period_end && (!contract.end_date || contract.end_date >= run.period_end),
    );
    return paying?.employment_kind ?? 'FULL_TIME';
  };
  const share = <T extends string>(of: (slip: Payslip) => T, value: T) => {
    const these = slips.filter((slip) => of(slip) === value);
    return { people: these.length, net: these.reduce((sum, slip) => sum + slip.net_amount, 0) };
  };
  return {
    by_salary_destination: DESTINATIONS.map((destination) => ({ destination, ...share(destinationOf, destination) })),
    by_employment_kind: KINDS.map((kind) => ({ kind, ...share(kindOf, kind) })),
  };
}
