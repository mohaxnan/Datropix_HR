import { http, HttpResponse, type RequestHandler } from 'msw';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import type { AlertSettings, Notification, NotificationPage } from '@/modules/notifications/notificationsApi';

/**
 * MSW handlers for `/v1/me/notifications/*` and `/v1/alerts/settings` (T-0130 contract): the signed-in
 * user's notifications (unread first, newest first, cursor = offset), unread count, mark read / all read,
 * and the alert settings with the server's validation. Synthetic data only.
 */

/** Daily-scan kinds a company may switch off (server: `ALERT_SWITCHABLE_KINDS`). */
const SWITCHABLE: ReadonlyArray<string> = [
  'DOCUMENT_EXPIRING',
  'CONTRACT_ENDING',
  'PROBATION_ENDING',
  'CUSTODY_UNACKNOWLEDGED',
  'APPROVAL_PENDING_LONG',
];

const pad = (n: number) => n.toString(16).padStart(12, '0');
export const notificationId = (n: number) => `a1e70000-0000-4000-8000-${pad(n)}`;
const entityId = (n: number) => `e0000000-0000-4000-8000-${pad(n)}`;
const EMPLOYEE = {
  id: 'e1000000-0000-4000-8000-000000000001',
  employee_code: 'EMP-001',
  full_name_ar: 'موظف تجريبي',
  full_name_en: 'Test Employee',
};
const NO_PARAMS: Notification['params'] = {
  request_type_code: null,
  decision: null,
  document_type: null,
  letter_type: null,
  due_date: null,
  threshold_days: null,
  period: null,
  run_id: null,
  pending_days: null,
};

function make(n: number, kind: Notification['kind'], entity: Notification['entity_type'], params: Partial<Notification['params']>, read = false): Notification {
  return {
    id: notificationId(n),
    kind,
    entity_type: entity,
    entity_id: entityId(n),
    employee: EMPLOYEE,
    params: { ...NO_PARAMS, ...params },
    read,
    created_at: `2026-12-${String(12 - (n % 10)).padStart(2, '0')}T06:00:00Z`,
  };
}

const LEGAL_ENTITY = { id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: MOCK_LEGAL_ENTITIES[0]!.name_ar, name_en: MOCK_LEGAL_ENTITIES[0]!.name_en };

/** A varied sample: every entity type, scan thresholds, read and unread. */
export function sampleNotifications(): Notification[] {
  return [
    make(1, 'APPROVAL_WAITING', 'APPROVAL_REQUEST', { request_type_code: 'leave' }),
    make(2, 'DOCUMENT_EXPIRING', 'IDENTITY_DOCUMENT', { document_type: 'IQAMA', due_date: '2027-01-11', threshold_days: 30 }),
    make(3, 'CONTRACT_ENDING', 'CONTRACT', { due_date: '2026-12-19', threshold_days: 7 }),
    make(4, 'PAYSLIP_AVAILABLE', 'PAYSLIP', { period: '2026-11', run_id: 'f0000000-0000-4000-8000-000000000001' }),
    make(5, 'LETTER_READY', 'HR_LETTER', { letter_type: 'SALARY_CERTIFICATE' }, true),
    make(6, 'CUSTODY_UNACKNOWLEDGED', 'CUSTODY_ASSIGNMENT', { due_date: '2026-12-08', pending_days: 3 }, true),
    make(7, 'VIOLATION_DECIDED', 'VIOLATION', { decision: 'APPROVED' }, true),
    // T-0191: a payroll run names its month and legal entity, no employee.
    {
      ...make(8, 'REQUEST_APPROVED', 'APPROVAL_REQUEST', { request_type_code: 'payroll_run', period: '2026-11', legal_entity_id: LEGAL_ENTITY.id }, true),
      employee: null,
      legal_entity: LEGAL_ENTITY,
    },
  ];
}

/**
 * T-0173 E10: the company's notice mails are not getting out, to who manages e-mail. No employee; `entity_id` = the
 * company; `state` AUTH_FAILED (sending paused) or FAILING.
 */
export function emailFailingNotifications(): Notification[] {
  return (['FAILING', 'AUTH_FAILED'] as const).map((state, index) => ({
    ...make(30 + index, 'EMAIL_DELIVERY_FAILING', 'EMAIL_SENDING', { state }),
    employee: null,
  }));
}

/** T-0228: I am asked about a loan, and a colleague answered about the one I requested for him. */
export function consentNotifications(loans: { mine: { id: string }; refused: { id: string } }, colleague: typeof EMPLOYEE): Notification[] {
  const { id, employee_code, full_name_ar, full_name_en } = colleague;
  return [
    { ...make(20, 'LOAN_CONSENT_ASKED', 'LOAN', {}), entity_id: loans.mine.id },
    { ...make(21, 'LOAN_CONSENT_ANSWERED', 'LOAN', { decision: 'REFUSED' }), entity_id: loans.refused.id, employee: { id, employee_code, full_name_ar, full_name_en } },
  ];
}

export interface NotificationsDb {
  items: Notification[];
  settings: AlertSettings;
}

export function createNotificationsDb(items: Notification[] = sampleNotifications()): NotificationsDb {
  return { items, settings: { lead_days: [60, 30, 7], custody_ack_days: 3, approval_pending_days: 3, disabled_kinds: [] } };
}

const notFound = () =>
  HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'not found', request_id: null, details: [] } }, { status: 404 });

function invalid(details: Array<{ field: string; code: string }>) {
  return HttpResponse.json(
    { error: { code: 'VALIDATION_FAILED', message: 'invalid', request_id: null, details } },
    { status: 422 },
  );
}

function ordered(items: Notification[]): Notification[] {
  return [...items].sort((a, b) => Number(a.read) - Number(b.read) || b.created_at.localeCompare(a.created_at));
}

export function createNotificationsHandlers(db: NotificationsDb): RequestHandler[] {
  return [
    http.get('*/v1/me/notifications/unread-count', () =>
      HttpResponse.json({ unread: db.items.filter((item) => !item.read).length }),
    ),
    http.post('*/v1/me/notifications/read-all', () => {
      db.items = db.items.map((item) => ({ ...item, read: true }));
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/me/notifications/:id/read', ({ params }) => {
      const found = db.items.find((item) => item.id === params.id);
      if (!found) return notFound();
      found.read = true;
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/me/notifications', ({ request }) => {
      const url = new URL(request.url);
      const limit = Math.min(200, Math.max(1, Number(url.searchParams.get('limit') ?? 50)));
      const offset = Number(url.searchParams.get('cursor') ?? 0);
      const unreadOnly = url.searchParams.get('unread_only') === 'true';
      const all = ordered(unreadOnly ? db.items.filter((item) => !item.read) : db.items);
      const items = all.slice(offset, offset + limit);
      const more = offset + limit < all.length;
      const page: NotificationPage = { items, page: { has_more: more, next_cursor: more ? String(offset + limit) : null } };
      return HttpResponse.json(page);
    }),
    http.get('*/v1/alerts/settings', () => HttpResponse.json(db.settings)),
    http.put('*/v1/alerts/settings', async ({ request }) => {
      const body = (await request.json()) as AlertSettings;
      const details: Array<{ field: string; code: string }> = [];
      if (body.lead_days.length < 1 || body.lead_days.length > 5) details.push({ field: 'lead_days', code: 'OUT_OF_RANGE' });
      body.lead_days.forEach((days, index) => {
        if (days < 1 || days > 365) details.push({ field: `lead_days[${index}]`, code: 'OUT_OF_RANGE' });
        else if (body.lead_days.indexOf(days) !== index) details.push({ field: `lead_days[${index}]`, code: 'DUPLICATE' });
      });
      if (body.custody_ack_days < 1 || body.custody_ack_days > 90) details.push({ field: 'custody_ack_days', code: 'OUT_OF_RANGE' });
      if (body.approval_pending_days < 1 || body.approval_pending_days > 90) {
        details.push({ field: 'approval_pending_days', code: 'OUT_OF_RANGE' });
      }
      const off = body.disabled_kinds ?? [];
      off.forEach((kind, index) => {
        if (kind === 'BANK_ACCOUNT_CHANGED') details.push({ field: `disabled_kinds[${index}]`, code: 'NOT_SWITCHABLE' });
        else if (!SWITCHABLE.includes(kind)) details.push({ field: `disabled_kinds[${index}]`, code: 'INVALID_VALUE' });
      });
      if (details.length) return invalid(details);
      db.settings = { ...body, lead_days: [...body.lead_days].sort((a, b) => b - a), disabled_kinds: [...new Set(off)] };
      return HttpResponse.json(db.settings);
    }),
  ];
}
