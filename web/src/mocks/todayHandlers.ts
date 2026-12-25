import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';

/**
 * MSW handlers for `/v1/today/*` (contracts/openapi.yaml, T-0119), typed against the generated
 * schemas so a contract change breaks the build here, not silently in the UI. Backed by a small
 * in-memory store. Synthetic data only (CONSTRAINTS: no real personal data). Dates are relative to
 * `now` in Saudi time so the board always looks current.
 */

type EmployeeRef = Schemas['EmployeeRef'];
type Alert = Schemas['Alert'];

const DAY_MS = 86_400_000;
const RIYADH_OFFSET_MS = 3 * 3_600_000;
const hex = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${hex(n)}`;

/** The civil date `offsetDays` from `now`, in Saudi time (UTC+3, no DST). */
function civil(now: Date, offsetDays = 0): string {
  return new Date(now.getTime() + RIYADH_OFFSET_MS + offsetDays * DAY_MS).toISOString().slice(0, 10);
}

function recorded(gregorian: string): Schemas['RecordedDate'] {
  return { calendar_source: 'GREGORIAN', gregorian, hijri: null };
}

function person(n: number, ar: string, en: string): EmployeeRef {
  return { id: uuid('e0000000', n), employee_code: `EMP-${String(n).padStart(4, '0')}`, full_name_ar: ar, full_name_en: en };
}

const PEOPLE = [
  person(1, 'موظف تجريبي أول', 'Sample Employee One'),
  person(2, 'موظفة تجريبية ثانية', 'Sample Employee Two'),
  person(3, 'موظف تجريبي ثالث', 'Sample Employee Three'),
  person(4, 'موظفة تجريبية رابعة', 'Sample Employee Four'),
  person(5, 'موظف تجريبي خامس', 'Sample Employee Five'),
] as const;
const P = (i: number): EmployeeRef => PEOPLE[i]!;

export type TodaySection = 'summary' | 'documents' | 'contracts' | 'absences' | 'peopleEvents' | 'headcount' | 'alerts' | 'alertActions';

export interface TodayDb {
  now: () => Date;
  approvals: Schemas['ApprovalCounts'];
  documents: Array<{ employee: EmployeeRef; document_type: Schemas['DocumentType']; days_left: number }>;
  contracts: Schemas['ContractDate'][];
  /** Leave covering today. */
  onLeaveToday: Schemas['AbsenceItem'][];
  /** Leave elsewhere in this week (not today). */
  onLeaveRestOfWeek: Schemas['AbsenceItem'][];
  newHires: Schemas['PersonDate'][];
  birthdaysEnabled: boolean;
  birthdays: Schemas['PersonDate'][];
  headcount: Schemas['Headcount'];
  alerts: Array<Alert & { dismissed: boolean }>;
  /** Set to a status (e.g. 403) to make that section's calls fail. */
  failures: Partial<Record<TodaySection, number>>;
}

export function createTodayDb({ now = () => new Date() }: { now?: () => Date } = {}): TodayDb {
  const today = now();
  const days = (n: number) => civil(today, n);
  const alert = (n: number, fields: Omit<Alert, 'id' | 'created_at' | 'due_date' | 'read'> & { read?: boolean }) => ({
    id: uuid('f0000000', n),
    created_at: new Date(today.getTime() - n * 3_600_000).toISOString(),
    due_date: days(fields.days_left),
    read: false,
    dismissed: false,
    ...fields,
  });
  return {
    now,
    approvals: { pending_for_me: 2, overdue_for_me: 1 },
    documents: [
      { employee: P(0), document_type: 'IQAMA', days_left: -3 },
      { employee: P(1), document_type: 'PASSPORT', days_left: 5 },
      { employee: P(2), document_type: 'WORK_PERMIT', days_left: 21 },
      { employee: P(3), document_type: 'IQAMA', days_left: 45 },
      { employee: P(4), document_type: 'PASSPORT', days_left: 80 },
    ],
    contracts: [
      { employee: P(2), contract_id: uuid('c0000000', 1), kind: 'PROBATION_END', date: days(4), days_left: 4 },
      { employee: P(4), contract_id: uuid('c0000000', 2), kind: 'CONTRACT_END', date: days(56), days_left: 56 },
    ],
    onLeaveToday: [
      { employee: P(0), leave_request_id: uuid('l0000000', 1), leave_type_code: 'ANNUAL', start_date: days(-2), end_date: days(3) },
    ],
    onLeaveRestOfWeek: [
      // A private type as the board shows it to everyone (T-0178 R8, T-0247): code `private`.
      { employee: P(3), leave_request_id: uuid('l0000000', 2), leave_type_code: 'private', start_date: days(2), end_date: days(3) },
    ],
    newHires: [{ employee: P(4), date: days(-1) }],
    birthdaysEnabled: true,
    birthdays: [{ employee: P(1), date: days(2) }],
    headcount: {
      total: 42,
      by_legal_entity: [
        { legal_entity_id: uuid('b0000000', 1), name_ar: 'الكيان الرئيسي', name_en: 'Main entity', count: 30 },
        { legal_entity_id: uuid('b0000000', 2), name_ar: 'الكيان الفرعي', name_en: 'Branch entity', count: 12 },
      ],
      by_org_unit: [
        { org_unit_id: uuid('a0000000', 1), name_ar: 'العمليات', name_en: 'Operations', count: 24 },
        { org_unit_id: uuid('a0000000', 2), name_ar: 'المالية', name_en: 'Finance', count: 8 },
        { org_unit_id: null, name_ar: null, name_en: null, count: 6 },
        { org_unit_id: uuid('a0000000', 4), name_ar: 'المبيعات', name_en: 'Sales', count: 4 },
      ],
    },
    alerts: [
      alert(1, { kind: 'DOCUMENT_EXPIRING', detail_code: 'IQAMA', employee: P(0), subject_id: uuid('d0000000', 1), days_left: -3, threshold_days: 0 }),
      alert(2, { kind: 'APPROVAL_OVERDUE', detail_code: null, employee: P(1), subject_id: uuid('r0000000', 1), days_left: -1, threshold_days: 0 }),
      alert(3, { kind: 'CONTRACT_ENDING', detail_code: null, employee: P(4), subject_id: uuid('c0000000', 2), days_left: 56, threshold_days: 60, read: true }),
    ],
    failures: {},
  };
}

function error(status: number) {
  const code = status === 403 ? 'FORBIDDEN' : status === 404 ? 'NOT_FOUND' : 'INTERNAL';
  return HttpResponse.json(
    { error: { code, message: 'mock', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details: [] } } satisfies Schemas['ErrorResponse'],
    { status },
  );
}

function withinDays(url: URL, fallback: number): number {
  const value = Number(url.searchParams.get('within_days'));
  return Number.isInteger(value) && value > 0 ? value : fallback;
}

export function createTodayHandlers(db: TodayDb = createTodayDb()): RequestHandler[] {
  const fail = (section: TodaySection) => db.failures[section];
  const today = () => civil(db.now());
  /** Sunday–Saturday week (setting `work.week_start` default) containing today. */
  const week = () => {
    const now = db.now();
    const weekday = new Date(`${civil(now)}T00:00:00Z`).getUTCDay();
    return { week_start: civil(now, -weekday), week_end: civil(now, 6 - weekday) };
  };
  const visibleAlerts = () => db.alerts.filter((a) => !a.dismissed);
  const strip = (stored: Alert & { dismissed: boolean }): Alert => {
    const copy: Partial<typeof stored> = { ...stored };
    delete copy.dismissed;
    return copy as Alert;
  };
  const documentRows = (within: number): Schemas['ExpiringDocument'][] =>
    db.documents
      .filter((d) => d.days_left <= within)
      .sort((a, b) => a.days_left - b.days_left)
      .map((d, i) => ({
        document_id: uuid('d0000000', i + 1),
        document_type: d.document_type,
        employee_id: d.employee.id,
        employee_code: d.employee.employee_code,
        employee_full_name_ar: d.employee.full_name_ar,
        employee_full_name_en: d.employee.full_name_en,
        expiry_date: recorded(civil(db.now(), d.days_left)),
        days_left: d.days_left,
      }));

  return [
    http.get('*/v1/today/summary', () => {
      if (fail('summary')) return error(fail('summary')!);
      const count = (n: number) => db.documents.filter((d) => d.days_left >= 0 && d.days_left <= n).length;
      return HttpResponse.json({
        as_of: today(),
        ...week(),
        unread_alerts: visibleAlerts().filter((a) => !a.read).length,
        approvals: db.approvals,
        documents: {
          expired: db.documents.filter((d) => d.days_left < 0).length,
          within_30_days: count(30),
          within_60_days: count(60),
          within_90_days: count(90),
          by_type: [],
        },
        contracts_ending_90_days: db.contracts.filter((c) => c.kind === 'CONTRACT_END').length,
        probation_ending_30_days: db.contracts.filter((c) => c.kind === 'PROBATION_END' && c.days_left <= 30).length,
        headcount: db.headcount.total,
        on_leave_today: db.onLeaveToday.length,
        on_leave_this_week: db.onLeaveToday.length + db.onLeaveRestOfWeek.length,
        new_hires_this_week: db.newHires.length,
        birthdays_this_week: db.birthdaysEnabled ? db.birthdays.length : null,
      } satisfies Schemas['TodaySummary']);
    }),
    http.get('*/v1/today/documents', ({ request }) => {
      if (fail('documents')) return error(fail('documents')!);
      return HttpResponse.json({ items: documentRows(withinDays(new URL(request.url), 90)) } satisfies Schemas['ExpiringDocumentList']);
    }),
    http.get('*/v1/today/contracts', ({ request }) => {
      if (fail('contracts')) return error(fail('contracts')!);
      const within = withinDays(new URL(request.url), 90);
      return HttpResponse.json({ items: db.contracts.filter((c) => c.days_left <= within) } satisfies Schemas['ContractDateList']);
    }),
    http.get('*/v1/today/absences', () => {
      if (fail('absences')) return error(fail('absences')!);
      return HttpResponse.json({
        as_of: today(),
        ...week(),
        today: db.onLeaveToday,
        this_week: [...db.onLeaveToday, ...db.onLeaveRestOfWeek],
      } satisfies Schemas['Absences']);
    }),
    http.get('*/v1/today/people-events', () => {
      if (fail('peopleEvents')) return error(fail('peopleEvents')!);
      return HttpResponse.json({
        ...week(),
        new_hires: db.newHires,
        birthdays_enabled: db.birthdaysEnabled,
        birthdays: db.birthdaysEnabled ? db.birthdays : [],
      } satisfies Schemas['PeopleEvents']);
    }),
    http.get('*/v1/today/headcount', () => {
      if (fail('headcount')) return error(fail('headcount')!);
      return HttpResponse.json(db.headcount satisfies Schemas['Headcount']);
    }),
    http.get('*/v1/today/alerts', ({ request }) => {
      if (fail('alerts')) return error(fail('alerts')!);
      const url = new URL(request.url);
      const limit = Number(url.searchParams.get('limit')) || 50;
      const start = Number(url.searchParams.get('cursor') ?? 0);
      const unreadOnly = url.searchParams.get('unread_only') === 'true';
      const all = visibleAlerts()
        .filter((a) => !unreadOnly || !a.read)
        .sort((a, b) => a.due_date.localeCompare(b.due_date));
      const next = start + limit < all.length ? String(start + limit) : null;
      return HttpResponse.json({
        items: all.slice(start, start + limit).map(strip),
        page: { next_cursor: next, has_more: next !== null },
      } satisfies Schemas['AlertPage']);
    }),
    http.post('*/v1/today/alerts/:alertId/read', ({ params }) => {
      if (fail('alertActions')) return error(fail('alertActions')!);
      const found = visibleAlerts().find((a) => a.id === params.alertId);
      if (!found) return error(404);
      found.read = true;
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/today/alerts/:alertId/dismiss', ({ params }) => {
      if (fail('alertActions')) return error(fail('alertActions')!);
      const found = visibleAlerts().find((a) => a.id === params.alertId);
      if (!found) return error(404);
      found.dismissed = true;
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
