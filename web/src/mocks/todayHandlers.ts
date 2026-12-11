import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  TodayAbsence,
  TodayAlert,
  TodayContractEnding,
  TodayExpiringDocument,
  TodayHeadcount,
  TodayNewHire,
  TodayPendingApproval,
} from '@/modules/today/todayContract';

/**
 * MSW handlers for the DRAFT `/v1/today/*` API (web/src/modules/today/todayContract.ts), backed by a
 * small in-memory store. Synthetic data only (CONSTRAINTS: no real personal data). Dates are relative
 * to `now` so the board always looks current.
 */

const DAY_MS = 86_400_000;
const hex = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${hex(n)}`;

function civil(now: Date, offsetDays: number): string {
  return new Date(now.getTime() + offsetDays * DAY_MS).toISOString().slice(0, 10);
}

function person(n: number, ar: string, en: string) {
  return {
    employee_id: uuid('e0000000', n),
    employee_code: `EMP-${String(n).padStart(4, '0')}`,
    employee_full_name_ar: ar,
    employee_full_name_en: en,
  };
}

const PEOPLE = [
  person(1, 'موظف تجريبي أول', 'Sample Employee One'),
  person(2, 'موظفة تجريبية ثانية', 'Sample Employee Two'),
  person(3, 'موظف تجريبي ثالث', 'Sample Employee Three'),
  person(4, 'موظفة تجريبية رابعة', 'Sample Employee Four'),
  person(5, 'موظف تجريبي خامس', 'Sample Employee Five'),
] as const;

export interface TodayDb {
  now: () => Date;
  documents: TodayExpiringDocument[];
  contracts: TodayContractEnding[];
  approvals: TodayPendingApproval[];
  onLeaveToday: TodayAbsence[];
  onLeaveLater: TodayAbsence[];
  hires: TodayNewHire[];
  headcount: Omit<TodayHeadcount, 'as_of'>;
  alerts: Array<TodayAlert & { dismissed: boolean }>;
  /** Set to a status (e.g. 403) to make every `/v1/today/<section>` call for that section fail. */
  failures: Partial<Record<string, number>>;
}

export function createTodayDb({ now = () => new Date() }: { now?: () => Date } = {}): TodayDb {
  const today = now();
  const days = (n: number) => civil(today, n);
  const docs: Array<[number, TodayExpiringDocument['document_type'], number]> = [
    [0, 'IQAMA', -3],
    [1, 'PASSPORT', 5],
    [2, 'WORK_PERMIT', 21],
    [3, 'IQAMA', 45],
    [4, 'PASSPORT', 80],
  ];
  return {
    now,
    documents: docs.map(([p, type, left], i) => ({
      ...PEOPLE[p]!,
      document_id: uuid('d0000000', i + 1),
      document_type: type,
      expiry_date: days(left),
      days_left: left,
    })),
    contracts: [
      { ...PEOPLE[2]!, contract_id: uuid('c0000000', 1), kind: 'PROBATION_END', end_date: days(4), days_left: 4 },
      { ...PEOPLE[4]!, contract_id: uuid('c0000000', 2), kind: 'CONTRACT_END', end_date: days(26), days_left: 26 },
    ],
    approvals: [
      {
        request_id: uuid('r0000000', 1),
        request_type_code: 'leave.annual',
        request_type_name_ar: 'طلب إجازة سنوية',
        request_type_name_en: 'Annual leave request',
        requester_name_ar: PEOPLE[1]!.employee_full_name_ar,
        requester_name_en: PEOPLE[1]!.employee_full_name_en,
        waiting_since: new Date(today.getTime() - 4 * DAY_MS).toISOString(),
        overdue: true,
      },
      {
        request_id: uuid('r0000000', 2),
        request_type_code: 'letter.salary',
        request_type_name_ar: 'طلب تعريف بالراتب',
        request_type_name_en: 'Salary certificate request',
        requester_name_ar: PEOPLE[3]!.employee_full_name_ar,
        requester_name_en: PEOPLE[3]!.employee_full_name_en,
        waiting_since: new Date(today.getTime() - 3 * 3_600_000).toISOString(),
        overdue: false,
      },
    ],
    onLeaveToday: [
      {
        ...PEOPLE[0]!,
        leave_request_id: uuid('l0000000', 1),
        leave_type_name_ar: 'إجازة سنوية',
        leave_type_name_en: 'Annual leave',
        start_date: days(-2),
        end_date: days(3),
      },
    ],
    onLeaveLater: [
      {
        ...PEOPLE[3]!,
        leave_request_id: uuid('l0000000', 2),
        leave_type_name_ar: 'إجازة مرضية',
        leave_type_name_en: 'Sick leave',
        start_date: days(2),
        end_date: days(3),
      },
    ],
    hires: [
      { ...PEOPLE[4]!, hire_date: days(-6), org_unit_name_ar: 'الموارد البشرية', org_unit_name_en: 'Human Resources' },
    ],
    headcount: {
      total: 42,
      by_legal_entity: [
        { id: uuid('b0000000', 1), name_ar: 'الكيان الرئيسي', name_en: 'Main entity', count: 30 },
        { id: uuid('b0000000', 2), name_ar: 'الكيان الفرعي', name_en: 'Branch entity', count: 12 },
      ],
      by_org_unit: [
        { id: uuid('a0000000', 1), name_ar: 'العمليات', name_en: 'Operations', count: 24 },
        { id: uuid('a0000000', 2), name_ar: 'المالية', name_en: 'Finance', count: 8 },
        { id: uuid('a0000000', 3), name_ar: 'الموارد البشرية', name_en: 'Human Resources', count: 6 },
        { id: uuid('a0000000', 4), name_ar: 'المبيعات', name_en: 'Sales', count: 4 },
      ],
    },
    alerts: [
      {
        alert_id: uuid('f0000000', 1),
        kind: 'DOCUMENT_EXPIRED',
        severity: 'CRITICAL',
        title_ar: 'إقامة منتهية لموظف',
        title_en: 'An employee iqama has expired',
        created_at: new Date(today.getTime() - 2 * 3_600_000).toISOString(),
        read_at: null,
        link: { kind: 'EMPLOYEE', id: PEOPLE[0]!.employee_id },
        dismissed: false,
      },
      {
        alert_id: uuid('f0000000', 2),
        kind: 'APPROVAL_OVERDUE',
        severity: 'WARNING',
        title_ar: 'طلب متأخر بانتظار موافقتك',
        title_en: 'A request waiting for you is overdue',
        created_at: new Date(today.getTime() - DAY_MS).toISOString(),
        read_at: null,
        link: { kind: 'APPROVAL_REQUEST', id: uuid('r0000000', 1) },
        dismissed: false,
      },
      {
        alert_id: uuid('f0000000', 3),
        kind: 'NEW_HIRE',
        severity: 'INFO',
        title_ar: 'انضم موظف جديد',
        title_en: 'A new employee joined',
        created_at: new Date(today.getTime() - 6 * DAY_MS).toISOString(),
        read_at: new Date(today.getTime() - 5 * DAY_MS).toISOString(),
        link: null,
        dismissed: false,
      },
    ],
    failures: {},
  };
}

function error(status: number) {
  const code = status === 403 ? 'FORBIDDEN' : status === 404 ? 'NOT_FOUND' : 'INTERNAL';
  return HttpResponse.json(
    { error: { code, message: 'mock', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details: [] } },
    { status },
  );
}

function limitOf(url: URL, fallback: number): number {
  const value = Number(url.searchParams.get('limit'));
  return Number.isInteger(value) && value > 0 ? value : fallback;
}

export function createTodayHandlers(db: TodayDb = createTodayDb()): RequestHandler[] {
  const asOf = () => db.now().toISOString();
  const fail = (section: string) => db.failures[section];
  const visibleAlerts = () => db.alerts.filter((a) => !a.dismissed);
  const strip = (alert: TodayAlert & { dismissed: boolean }): TodayAlert => {
    const copy: Partial<typeof alert> = { ...alert };
    delete copy.dismissed;
    return copy as TodayAlert;
  };

  return [
    http.get('*/v1/today/expiring-documents', ({ request }) => {
      if (fail('documents')) return error(fail('documents')!);
      const url = new URL(request.url);
      const within = Number(url.searchParams.get('within_days') ?? 60);
      const sorted = [...db.documents].sort((a, b) => a.days_left - b.days_left);
      const count = (n: number) => sorted.filter((d) => d.days_left >= 0 && d.days_left <= n).length;
      return HttpResponse.json({
        as_of: asOf(),
        counts: {
          expired: sorted.filter((d) => d.days_left < 0).length,
          within_30: count(30),
          within_60: count(60),
          within_90: count(90),
        },
        items: sorted.filter((d) => d.days_left <= within).slice(0, limitOf(url, 10)),
      });
    }),
    http.get('*/v1/today/contract-endings', ({ request }) => {
      if (fail('contracts')) return error(fail('contracts')!);
      const url = new URL(request.url);
      const within = Number(url.searchParams.get('within_days') ?? 30);
      return HttpResponse.json({
        as_of: asOf(),
        within_days: within,
        items: db.contracts.filter((c) => c.days_left <= within).slice(0, limitOf(url, 10)),
      });
    }),
    http.get('*/v1/today/approvals', ({ request }) => {
      if (fail('approvals')) return error(fail('approvals')!);
      const items = [...db.approvals].sort(
        (a, b) => Number(b.overdue) - Number(a.overdue) || a.waiting_since.localeCompare(b.waiting_since),
      );
      return HttpResponse.json({
        as_of: asOf(),
        pending_count: items.length,
        overdue_count: items.filter((a) => a.overdue).length,
        items: items.slice(0, limitOf(new URL(request.url), 10)),
      });
    }),
    http.get('*/v1/today/on-leave', () => {
      if (fail('leave')) return error(fail('leave')!);
      return HttpResponse.json({ as_of: asOf(), today: db.onLeaveToday, later_this_week: db.onLeaveLater });
    }),
    http.get('*/v1/today/new-hires', ({ request }) => {
      if (fail('hires')) return error(fail('hires')!);
      const url = new URL(request.url);
      return HttpResponse.json({
        as_of: asOf(),
        within_days: Number(url.searchParams.get('within_days') ?? 30),
        items: db.hires.slice(0, limitOf(url, 10)),
      });
    }),
    http.get('*/v1/today/headcount', () => {
      if (fail('headcount')) return error(fail('headcount')!);
      return HttpResponse.json({ as_of: asOf(), ...db.headcount });
    }),
    http.get('*/v1/today/alerts', ({ request }) => {
      if (fail('alerts')) return error(fail('alerts')!);
      const url = new URL(request.url);
      const limit = limitOf(url, 20);
      const start = Number(url.searchParams.get('cursor') ?? 0);
      const all = visibleAlerts().sort((a, b) => b.created_at.localeCompare(a.created_at));
      const page = all.slice(start, start + limit);
      const next = start + limit < all.length ? String(start + limit) : null;
      return HttpResponse.json({
        unread_count: all.filter((a) => a.read_at === null).length,
        items: page.map(strip),
        page: { next_cursor: next, has_more: next !== null },
      });
    }),
    http.post('*/v1/today/alerts/:alertId/read', ({ params }) => {
      if (fail('alertActions')) return error(fail('alertActions')!);
      const alert = visibleAlerts().find((a) => a.alert_id === params.alertId);
      if (!alert) return error(404);
      alert.read_at ??= db.now().toISOString();
      return HttpResponse.json(strip(alert));
    }),
    http.post('*/v1/today/alerts/:alertId/dismiss', ({ params }) => {
      if (fail('alertActions')) return error(fail('alertActions')!);
      const alert = visibleAlerts().find((a) => a.alert_id === params.alertId);
      if (!alert) return error(404);
      alert.dismissed = true;
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
