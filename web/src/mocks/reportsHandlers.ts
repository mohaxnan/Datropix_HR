import type { Schemas } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type JsonBodyType, type RequestHandler } from 'msw';
import { payrollResources } from '@datropix/i18n/payroll';
import type { Payslip } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/reports/*` (T-0129 contract): the catalog (403 when no report is allowed),
 * the eight JSON reports built from the synthetic people mock, and every `/xlsx` as a few bytes
 * with the spreadsheet media type. `?legal_entity_id` / `?org_unit_id` filter the employees; a
 * `from` after `to` answers 400 VALIDATION_FAILED like the server. Synthetic data only.
 */

type ReportCode = Schemas['ReportCode'];
type ReportEmployee = Schemas['ReportEmployee'];

export const ALL_REPORTS: readonly ReportCode[] = [
  'HEADCOUNT',
  'ATTENDANCE',
  'LEAVE',
  'PAYROLL',
  'EXPIRING_DOCUMENTS',
  'EOS_LIABILITY',
  'LOANS',
  'DISCIPLINE',
];

export const XLSX_TYPE = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

export interface ReportsDb {
  people: PeopleDb;
  /** What `GET /v1/reports` lists; empty → 403. */
  allowed: ReportCode[];
  /** The payroll mock: its stored payslips feed the payroll report and the handover sheet. Absent → made-up amounts. */
  payroll: PayrollDb | null;
}

export function createReportsDb({
  people,
  allowed = [...ALL_REPORTS],
  payroll = null,
}: {
  people: PeopleDb;
  allowed?: ReportCode[];
  payroll?: PayrollDb | null;
}): ReportsDb {
  return { people, allowed, payroll };
}

const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });

/** A department and every one below it (as the server's filter). */
function unitTree(db: ReportsDb, unitId: string): Set<string> {
  const tree = new Set([unitId]);
  for (let size = 0; size !== tree.size; ) {
    size = tree.size;
    for (const unit of db.people.orgUnits) if (unit.parent_id && tree.has(unit.parent_id)) tree.add(unit.id);
  }
  return tree;
}

function employeesOf(db: ReportsDb, url: URL): ReportEmployee[] {
  const entity = url.searchParams.get('legal_entity_id');
  const unitId = url.searchParams.get('org_unit_id');
  const units = unitId ? unitTree(db, unitId) : null;
  return db.people.employees
    .filter((e) => (!entity || e.legal_entity_id === entity) && (!units || (e.org_unit_id !== null && units.has(e.org_unit_id))))
    .map((e) => {
      const orgUnit = db.people.orgUnits.find((u) => u.id === e.org_unit_id) ?? null;
      return {
        id: e.id,
        employee_code: e.employee_code,
        full_name_ar: e.full_name_ar,
        full_name_en: e.full_name_en,
        org_unit_id: e.org_unit_id,
        org_unit_name_ar: orgUnit?.name_ar ?? null,
        org_unit_name_en: orgUnit?.name_en ?? null,
      };
    });
}

function period(db: ReportsDb, url: URL) {
  const to = url.searchParams.get('to') ?? addDays(db.people.today, -1);
  const from = url.searchParams.get('from') ?? `${to.slice(0, 8)}01`;
  return { from, to, valid: from <= to };
}

function countBy<T>(items: readonly T[], key: (item: T) => { key: string | null; ar: string | null; en: string | null }): Schemas['GroupCount'][] {
  const groups = new Map<string | null, Schemas['GroupCount']>();
  for (const item of items) {
    const k = key(item);
    const group = groups.get(k.key) ?? { key: k.key, name_ar: k.ar, name_en: k.en, count: 0 };
    group.count += 1;
    groups.set(k.key, group);
  }
  return [...groups.values()].sort((a, b) => b.count - a.count);
}

const unitKey = (e: ReportEmployee) => ({ key: e.org_unit_id, ar: e.org_unit_name_ar, en: e.org_unit_name_en });

function headcount(db: ReportsDb, url: URL): Schemas['HeadcountReport'] {
  const items = employeesOf(db, url);
  const source = db.people.employees;
  const saudi = items.filter((_, i) => i % 3 !== 2).length;
  const asOf = url.searchParams.get('as_of') ?? db.people.today;
  return {
    as_of: asOf,
    from: url.searchParams.get('from') ?? `${asOf.slice(0, 4)}-01-01`,
    to: url.searchParams.get('to') ?? asOf,
    total: items.length,
    saudi_count: saudi,
    non_saudi_count: items.length - saudi,
    saudi_share_bp: items.length ? Math.round((saudi * 10_000) / items.length) : 0,
    by_org_unit: countBy(items, unitKey),
    by_legal_entity: countBy(items, (e) => {
      const entity = MOCK_LEGAL_ENTITIES.find((le) => le.id === source.find((s) => s.id === e.id)?.legal_entity_id);
      return { key: entity?.id ?? null, ar: entity?.name_ar ?? null, en: entity?.name_en ?? null };
    }),
    by_position: countBy(items, () => ({ key: null, ar: null, en: null })),
    by_nationality_group: countBy(
      items.map((_, i) => i % 3 !== 2),
      (isSaudi) => (isSaudi ? { key: 'SAUDI', ar: 'سعودي', en: 'Saudi' } : { key: 'NON_SAUDI', ar: 'غير سعودي', en: 'Non-Saudi' }),
    ),
    by_gender: countBy(items, () => ({ key: 'MALE', ar: 'ذكر', en: 'Male' })),
    movement: [
      { month: asOf.slice(0, 7), hires: items.length ? 1 : 0, leavers: 0, headcount_end: items.length },
    ],
  };
}

const zeroTotals = (): Schemas['AttendanceTotals'] => ({
  absent_days: 0,
  early_leave_days: 0,
  early_leave_minutes: 0,
  holiday_days: 0,
  late_days: 0,
  late_minutes: 0,
  leave_days: 0,
  missing_punch_days: 0,
  not_scheduled_days: 0,
  present_days: 0,
  scheduled_days: 0,
  weekend_days: 0,
  worked_minutes: 0,
});

function attendance(db: ReportsDb, url: URL, p: { from: string; to: string }): Schemas['AttendanceReport'] {
  const totals = zeroTotals();
  const items = employeesOf(db, url).map((employee, i) => {
    const row = { ...zeroTotals(), scheduled_days: 20, present_days: 20 - (i % 3), absent_days: i % 3, late_days: i % 2, late_minutes: (i % 2) * 15, worked_minutes: (20 - (i % 3)) * 480 };
    for (const key of Object.keys(totals) as Array<keyof typeof totals>) totals[key] = (totals[key] ?? 0) + (row[key] ?? 0);
    return { employee, totals: row };
  });
  return { from: p.from, to: p.to, computed_to: p.to, items, totals };
}

function leave(db: ReportsDb, url: URL): Schemas['LeaveReport'] {
  const asOf = url.searchParams.get('as_of') ?? db.people.today;
  const items = employeesOf(db, url).map((employee, i) => ({
    employee,
    leave_type_code: 'ANNUAL',
    leave_type_name_ar: 'إجازة سنوية',
    leave_type_name_en: 'Annual leave',
    balance_rule: 'ACCRUAL' as const,
    entitled_x100: 2_100,
    used_x100: (i % 4) * 100,
    pending_x100: i % 5 === 0 ? 200 : 0,
    adjustment_x100: 0,
    forfeited_x100: 0,
    available_x100: 2_100 - (i % 4) * 100 - (i % 5 === 0 ? 200 : 0) + 50,
    // T-0253: every third employee also took a half day; the whole-days figure drops it, as the server's does.
    taken_in_period_days: i % 4,
    taken_in_period_x100: (i % 4) * 100 + (i % 3 === 1 ? 50 : 0),
  }));
  return {
    as_of: asOf,
    from: url.searchParams.get('from') ?? `${asOf.slice(0, 4)}-01-01`,
    to: asOf,
    // T-0247: the private types fold into one `private` total for a reader without company-wide `leave.paper.open`
    // (no per-employee row of a private type for him).
    by_type: items.length
      ? [
          { leave_type_code: 'ANNUAL', name_ar: 'إجازة سنوية', name_en: 'Annual leave', employee_count: items.length, available_x100: items.reduce((s, r) => s + r.available_x100, 0), taken_in_period_days: Math.floor(items.reduce((s, r) => s + r.taken_in_period_x100, 0) / 100), taken_in_period_x100: items.reduce((s, r) => s + r.taken_in_period_x100, 0) },
          { leave_type_code: 'private', name_ar: 'إجازة', name_en: 'Leave', employee_count: 1, available_x100: 0, taken_in_period_days: 10, taken_in_period_x100: 1_000 },
        ]
      : [],
    items,
  };
}

function payroll(db: ReportsDb, url: URL, runId: string): Schemas['PayrollReport'] {
  const run = db.payroll?.runs.find((candidate) => candidate.id === runId);
  const slips = run ? (db.payroll!.payslips.get(run.id) ?? []) : null;
  const entity = MOCK_LEGAL_ENTITIES.find((candidate) => candidate.id === run?.legal_entity_id) ?? MOCK_LEGAL_ENTITIES[0]!;
  const sum = (rows: Schemas['PayrollAmounts'][]): Schemas['PayrollAmounts'] =>
    rows.reduce(
      (acc, r) => ({
        employee_count: acc.employee_count + r.employee_count,
        gross: acc.gross + r.gross,
        deductions: acc.deductions + r.deductions,
        net: acc.net + r.net,
        gosi_employee: acc.gosi_employee + r.gosi_employee,
        gosi_employer: acc.gosi_employer + r.gosi_employer,
      }),
      { employee_count: 0, gross: 0, deductions: 0, net: 0, gosi_employee: 0, gosi_employer: 0 },
    );
  const lineSum = (slip: Payslip, code: string) => slip.lines.reduce((total, line) => total + (line.code === code ? line.amount : 0), 0);
  const stored = slips?.flatMap((slip) => {
    const employee = employeesOf(db, url).find((candidate) => candidate.id === slip.employee_id);
    if (!employee) return [];
    return [
      {
        employee,
        gross: slip.gross_amount,
        deductions: slip.deduction_amount,
        gosi_employee: lineSum(slip, 'GOSI_EMPLOYEE'),
        gosi_employer: lineSum(slip, 'GOSI_EMPLOYER'),
        net: slip.net_amount,
      },
    ];
  });
  const items = stored ?? employeesOf(db, url).map((employee, i) => {
    const gross = 1_000_000 + i * 25_050;
    const gosi = Math.round(gross * 0.0975);
    const deductions = gosi + (i % 3) * 10_000;
    return { employee, gross, deductions, gosi_employee: gosi, gosi_employer: Math.round(gross * 0.1175), net: gross - deductions };
  });
  const amounts = (rows: typeof items) => sum(rows.map((r) => ({ employee_count: 1, gross: r.gross, deductions: r.deductions, net: r.net, gosi_employee: r.gosi_employee, gosi_employer: r.gosi_employer })));
  const units = new Map<string | null, typeof items>();
  for (const row of items) units.set(row.employee.org_unit_id, [...(units.get(row.employee.org_unit_id) ?? []), row]);
  return {
    run_id: runId,
    legal_entity_id: entity.id,
    legal_entity_name_ar: entity.name_ar,
    legal_entity_name_en: entity.name_en,
    month: run?.month ?? db.people.today.slice(0, 7),
    status: run?.status ?? 'CALCULATED',
    totals: amounts(items),
    by_org_unit: [...units.values()].map((rows) => ({
      org_unit_id: rows[0]!.employee.org_unit_id,
      name_ar: rows[0]!.employee.org_unit_name_ar,
      name_en: rows[0]!.employee.org_unit_name_en,
      amounts: amounts(rows),
    })),
    by_component: stored
      ? components(db, (slips ?? []).filter((slip) => stored.some((row) => row.employee.id === slip.employee_id)))
      : items.length
      ? [
          { code: 'BASIC', kind: 'EARNING', employee_count: items.length, amount: items.reduce((s, r) => s + r.gross, 0) },
          { code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION', employee_count: items.length, amount: items.reduce((s, r) => s + r.gosi_employee, 0) },
        ]
      : [],
    items,
  };
}

/** Totals per pay item, each with the name the server prints (company components: the newest name). */
function components(db: ReportsDb, slips: readonly Payslip[]): Schemas['ComponentTotal'][] {
  const totals = new Map<string, Schemas['ComponentTotal']>();
  for (const line of slips.flatMap((slip) => slip.lines)) {
    const key = `${line.kind}-${line.code}`;
    const own = db.payroll!.components.findLast((component) => component.code === line.code);
    const name = (locale: 'ar' | 'en') => {
      const known: Record<string, string> = payrollResources[locale].line;
      return known[line.code] ?? (locale === 'ar' ? own?.name_ar : own?.name_en) ?? line.code.replace(/_+/g, ' ');
    };
    const total = totals.get(key) ?? { code: line.code, kind: line.kind, name_ar: name('ar'), name_en: name('en'), employee_count: 0, amount: 0 };
    total.employee_count += 1;
    total.amount += line.amount;
    totals.set(key, total);
  }
  return [...totals.values()];
}

/** The handover files: the refusals of the contract (`HandoverInput`), in the server's order. */
function handover(db: ReportsDb, input: Schemas['HandoverInput'], pdf: boolean) {
  if (!db.allowed.includes('PAYROLL')) return error(403, 'FORBIDDEN');
  const refuse = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);
  const run = db.payroll?.runs.find((candidate) => candidate.id === input.run_id);
  if (input.employee_ids && input.org_unit_id) return refuse('employee_ids', 'NOT_WITH_ORG_UNIT');
  if (input.employee_ids && (input.employee_ids.length < 1 || input.employee_ids.length > 500)) return refuse('employee_ids', 'OUT_OF_RANGE');
  if (!run) return error(404, 'NOT_FOUND');
  if (run.status !== 'APPROVED' && run.status !== 'LOCKED') return error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_APPROVED' }]);
  const units = input.org_unit_id ? unitTree(db, input.org_unit_id) : null;
  const slips = (db.payroll!.payslips.get(run.id) ?? []).filter((slip) => {
    if (input.employee_ids) return input.employee_ids.includes(slip.employee_id);
    const unit = db.people.employees.find((employee) => employee.id === slip.employee_id)?.org_unit_id;
    return !units || (!!unit && units.has(unit));
  });
  if (input.employee_ids && slips.length !== new Set(input.employee_ids).size) return refuse('employee_ids', 'NOT_IN_RUN');
  if (slips.length === 0) return refuse(input.org_unit_id ? 'org_unit_id' : 'run_id', 'NO_EMPLOYEES');
  const perEmployee = pdf && input.layout === 'PER_EMPLOYEE';
  const printed = perEmployee ? slips.filter((slip) => slip.net_amount > 0) : slips;
  if (printed.length === 0) return refuse('layout', 'NOTHING_TO_HAND_OVER');
  if (printed.length > (perEmployee ? 300 : 1_000)) return refuse('org_unit_id', 'TOO_MANY_ROWS');
  const type = pdf ? 'application/pdf' : XLSX_TYPE;
  return new HttpResponse(new Blob([pdf ? '%PDF-mock' : 'xlsx:handover'], { type }), { headers: { 'Content-Type': type } });
}

function expiringDocuments(db: ReportsDb, url: URL): Schemas['ExpiringDocumentsReport'] {
  const within = Number(url.searchParams.get('within_days') ?? 90);
  const employees = employeesOf(db, url);
  const documents = employees.slice(0, 3).map((employee, i) => {
    const days = [-5, 0, 20][i]!;
    const gregorian = addDays(db.people.today, days);
    return {
      document_id: `0d000000-0000-4000-8000-00000000000${i + 1}`,
      document_type: (['IQAMA', 'PASSPORT', 'WORK_PERMIT'] as const)[i]!,
      employee,
      days_left: days,
      expiry_date: { gregorian, hijri: null, calendar_source: 'GREGORIAN' as const },
    };
  });
  const contracts = employees.slice(3, 4).map((employee) => ({
    contract_id: '0c000000-0000-4000-8000-000000000001',
    kind: 'CONTRACT_END' as const,
    employee,
    date: addDays(db.people.today, 45),
    days_left: 45,
  }));
  return {
    as_of: db.people.today,
    within_days: within,
    expired_count: documents.filter((d) => d.days_left < 0).length,
    documents: documents.filter((d) => d.days_left <= within),
    contracts: contracts.filter((c) => c.days_left <= within),
  };
}

function eos(db: ReportsDb, url: URL): Schemas['EosLiabilityReport'] {
  const items: Schemas['EosLiabilityRow'][] = employeesOf(db, url).map((employee, i) => {
    // T-0140: the second employee has no contract on the date → the wage is missing, not 0.
    if (i === 1) {
      return {
        employee,
        hire_date: '2024-05-01',
        service: { years: 2, months: 7, days: 0 },
        service_days: 945,
        wage_base: null,
        award: null,
        leave_days_x100: 800,
        leave_encashment: null,
        total: null,
        warnings: ['NO_CONTRACT'],
      };
    }
    const award = 1_500_000 + i * 10_000;
    const leave = 120_000;
    return {
      employee,
      hire_date: '2020-03-01',
      service: { years: 6, months: 9, days: 11 },
      service_days: 2_477,
      wage_base: 1_000_000,
      award,
      leave_days_x100: 1_250,
      leave_encashment: leave,
      total: award + leave,
      warnings: i === 0 ? ['NO_ANNUAL_LEAVE_TYPE'] : i === 2 ? ['FORMULA_STOPPED'] : [],
    };
  });
  const sum = (pick: (row: Schemas['EosLiabilityRow']) => number | null) => items.reduce((s, r) => s + (pick(r) ?? 0), 0);
  return {
    as_of: url.searchParams.get('as_of') ?? db.people.today,
    rules_effective_from: '2026-01-01',
    rules_need_verification: true,
    award_total: sum((r) => r.award),
    leave_encashment_total: sum((r) => r.leave_encashment),
    total: sum((r) => r.total),
    missing_wage_count: items.filter((r) => r.wage_base === null).length,
    items,
  };
}

function loans(db: ReportsDb, url: URL): Schemas['LoansReport'] {
  const items = employeesOf(db, url)
    .filter((_, i) => i % 3 === 0)
    .map((employee, i, all): Schemas['LoansReport']['items'][number] => ({
      loan_id: `0f000000-0000-4000-8000-${(i + 1).toString().padStart(12, '0')}`,
      employee,
      kind: i % 2 === 0 ? ('LOAN' as const) : ('ADVANCE' as const),
      principal: 600_000,
      // The last one is approved and not paid out yet (T-0193).
      ...(i > 0 && i === all.length - 1
        ? { repaid: 0, outstanding: 0, awaiting_payout: 600_000, open_installments: 6 }
        : // Of the second one a part is forgiven, and a payroll run still deducts the rest (T-0279 S4).
          i === 1
          ? { repaid: 200_000, forgiven: 300_000, outstanding: 100_000, open_installments: 1 }
          : { repaid: 200_000, outstanding: 400_000, open_installments: 4 }),
      installment_count: 6,
      next_due_month: db.people.today.slice(0, 7),
    }));
  const toPayOut = (rows: typeof items) => {
    const amounts = rows.flatMap((row) => row.awaiting_payout ?? []);
    return amounts.length > 0 ? amounts.reduce((sum, amount) => sum + amount, 0) : undefined;
  };
  const byKind = (['LOAN', 'ADVANCE'] as const)
    .map((kind) => {
      const rows = items.filter((r) => r.kind === kind);
      return { kind, loan_count: rows.length, principal: rows.reduce((s, r) => s + r.principal, 0), outstanding: rows.reduce((s, r) => s + r.outstanding, 0), awaiting_payout: toPayOut(rows) };
    })
    .filter((row) => row.loan_count > 0);
  return {
    as_of: db.people.today,
    loan_count: items.length,
    employee_count: new Set(items.map((r) => r.employee.id)).size,
    outstanding_total: items.reduce((s, r) => s + r.outstanding, 0),
    awaiting_payout_total: toPayOut(items),
    by_kind: byKind,
    items,
  };
}

function discipline(db: ReportsDb, url: URL, p: { from: string; to: string }): Schemas['DisciplineReport'] {
  const items = employeesOf(db, url)
    .filter((_, i) => i % 4 === 1)
    .map((employee) => ({ employee, violations: 2, approved: 1, pending: 1, approved_deductions: 15_000 }));
  const total = items.reduce((s, r) => s + r.violations, 0);
  return {
    from: p.from,
    to: p.to,
    total,
    approved_deductions: items.reduce((s, r) => s + r.approved_deductions, 0),
    by_status: total
      ? [
          { key: 'APPROVED', name_ar: 'معتمدة', name_en: 'Approved', count: total / 2 },
          { key: 'PENDING_APPROVAL', name_ar: 'بانتظار الاعتماد', name_en: 'Pending approval', count: total / 2 },
        ]
      : [],
    by_penalty_kind: total ? [{ key: 'DEDUCTION', name_ar: 'حسم من الأجر', name_en: 'Pay deduction', count: total }] : [],
    by_violation_type: total
      ? [{ violation_code: 'LATE_15', name_ar: 'التأخر عن العمل', name_en: 'Late arrival', count: total, approved_deductions: items.reduce((s, r) => s + r.approved_deductions, 0) }]
      : [],
    items,
  };
}

/** `GET /v1/reports/<slug>` and `…/xlsx` for one report. */
function report(db: ReportsDb, code: ReportCode, slug: string, build: (url: URL) => JsonBodyType, { dated = false } = {}): RequestHandler[] {
  const guard = (url: URL) => {
    if (!db.allowed.includes(code)) return error(403, 'FORBIDDEN');
    if (dated && !period(db, url).valid) return error(400, 'VALIDATION_FAILED');
    return null;
  };
  return [
    http.get(`*/v1/reports/${slug}/xlsx`, ({ request }) => {
      const url = new URL(request.url);
      return guard(url) ?? new HttpResponse(new Blob([`xlsx:${slug}`], { type: XLSX_TYPE }), { headers: { 'Content-Type': XLSX_TYPE } });
    }),
    http.get(`*/v1/reports/${slug}`, ({ request }) => {
      const url = new URL(request.url);
      return guard(url) ?? HttpResponse.json(build(url));
    }),
  ];
}

export function createReportsHandlers(db: ReportsDb): RequestHandler[] {
  return [
    http.get('*/v1/reports', () => (db.allowed.length ? HttpResponse.json({ items: db.allowed }) : error(403, 'FORBIDDEN'))),
    ...report(db, 'HEADCOUNT', 'headcount', (url) => headcount(db, url)),
    ...report(db, 'ATTENDANCE', 'attendance', (url) => attendance(db, url, period(db, url)), { dated: true }),
    ...report(db, 'LEAVE', 'leave', (url) => leave(db, url)),
    ...report(db, 'PAYROLL', 'payroll', (url) => payroll(db, url, url.searchParams.get('run_id') ?? '')),
    http.post('*/v1/reports/payroll/handover/pdf', async ({ request }) => handover(db, (await request.json()) as Schemas['HandoverInput'], true)),
    http.post('*/v1/reports/payroll/handover/xlsx', async ({ request }) => handover(db, (await request.json()) as Schemas['HandoverInput'], false)),
    ...report(db, 'EXPIRING_DOCUMENTS', 'expiring-documents', (url) => expiringDocuments(db, url)),
    ...report(db, 'EOS_LIABILITY', 'eos-liability', (url) => eos(db, url)),
    ...report(db, 'LOANS', 'loans', (url) => loans(db, url)),
    ...report(db, 'DISCIPLINE', 'discipline', (url) => discipline(db, url, period(db, url)), { dated: true }),
  ];
}
