import { notificationsResources } from '@datropix/i18n/notifications';
import { act, renderHook, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import {
  type NotificationsDb,
  createNotificationsDb,
  createNotificationsHandlers,
  emailFailingNotifications,
  notificationId,
  sampleNotifications,
} from '@/mocks/notificationsHandlers';
import { initialTab } from '@/modules/people/EmployeeProfilePage';
import { renderScreen } from '@/test/fakeApi';
import { AlertSettingsPage } from './AlertSettingsPage';
import { EMAIL_MANAGE } from './emailApi';
import { NotificationBell, badgeText } from './NotificationBell';
import { NotificationsPage } from './NotificationsPage';
import type { Notification } from './notificationsApi';
import { KNOWN_KINDS, draftFrom, notificationHref, parseSettings, sentenceKey, serverErrors } from './notificationsModel';
import { UNREAD_POLL_MS, useUnreadCount } from './useUnreadCount';

vi.setConfig({ testTimeout: 20_000 });

function mockApi(db: NotificationsDb = createNotificationsDb(), extra: RequestHandler[] = []) {
  const seen: string[] = [];
  const spy = http.all('*', ({ request }) => {
    seen.push(`${request.method} ${new URL(request.url).pathname}${new URL(request.url).search}`);
  });
  const client = createMockApiClient([spy, ...extra, ...createNotificationsHandlers(db)]);
  return { client, db, seen };
}

type Over = Omit<Partial<Notification>, 'params'> & { params?: Partial<Notification['params']> };
const base = sampleNotifications()[0]!;
function notification(over: Over): Notification {
  return { ...base, ...over, params: { ...base.params, ...(over.params ?? {}) } };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/notifications');
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('notification model', () => {
  it('links each entity to its screen', () => {
    const employee = base.employee!.id;
    const href = (over: Over, managesCustody = false) =>
      notificationHref(notification(over), { managesCustody });
    expect(href({ entity_type: 'APPROVAL_REQUEST', entity_id: 'r1' })).toBe('/requests/r1');
    expect(href({ entity_type: 'HR_LETTER' })).toBe('/letters/mine');
    // Sent to the employee's own user: his own pages, never the HR screens (payroll / discipline).
    expect(href({ kind: 'PAYSLIP_AVAILABLE', entity_type: 'PAYSLIP', params: { run_id: 'run1' } }, true)).toBe('/me/payslips');
    expect(href({ kind: 'PAYSLIP_AVAILABLE', entity_type: 'PAYSLIP', employee: null })).toBe('/me/payslips');
    // T-0150: to HR the people who say that nothing arrived; to the employee his own payslip.
    expect(href({ kind: 'SALARY_NOT_RECEIVED', entity_type: 'PAYSLIP', params: { run_id: 'run1' } })).toBe('/payroll/runs/run1/payments?tab=denied');
    // T-0150 slice 3: to who records payments, the payments page of the salary's own month, where it is due again.
    expect(href({ kind: 'SALARY_CARRY_FAILED', entity_type: 'PAYSLIP', params: { run_id: 'run1' } })).toBe('/payroll/runs/run1/payments?tab=due');
    expect(href({ kind: 'SALARY_CARRY_FAILED', entity_type: 'PAYSLIP', params: {} })).toBe('/payroll/runs');
    for (const kind of ['SALARY_PAID', 'SALARY_RECEIPT_REMINDER', 'SALARY_SHEET_RECORDED', 'SALARY_RECORD_UNDONE'] as const) {
      expect(href({ kind, entity_type: 'PAYSLIP', params: { run_id: 'run1' } })).toBe('/me/payslips');
    }
    // To HR, never to the employee: the violation itself, where telling him is recorded (T-0327).
    expect(href({ kind: 'VIOLATION_NOT_TOLD', entity_type: 'VIOLATION', entity_id: 'v1' }, true)).toBe('/discipline/violations/v1');
    expect(href({ kind: 'VIOLATION_DECIDED', entity_type: 'VIOLATION', entity_id: 'v1' }, true)).toBe('/me/violations');
    expect(href({ kind: 'LETTER_READY', entity_type: 'HR_LETTER' }, true)).toBe('/letters/mine');
    // Sent to HR: the HR screens.
    expect(href({ kind: 'BANK_ACCOUNT_CHANGED', entity_type: 'EMPLOYEE', entity_id: 'x1' })).toBe('/people/employees/x1');
    expect(href({ kind: 'CUSTODY_ASSIGNED', entity_type: 'CUSTODY_ASSIGNMENT' }, true)).toBe('/custody/mine');
    expect(href({ kind: 'CUSTODY_UNACKNOWLEDGED', entity_type: 'CUSTODY_ASSIGNMENT' })).toBe('/custody/mine');
    // T-0154: an objection and a late return open the holder's custody, for who handles it; a request its list.
    expect(href({ kind: 'CUSTODY_RETURN_DUE', entity_type: 'CUSTODY_ASSIGNMENT' }, true)).toBe('/custody/mine');
    expect(href({ kind: 'CUSTODY_DISPUTED', entity_type: 'CUSTODY_ASSIGNMENT' }, true)).toBe(`/people/employees/${employee}?tab=custody`);
    expect(href({ kind: 'CUSTODY_RETURN_OVERDUE', entity_type: 'CUSTODY_ASSIGNMENT' }, true)).toBe(`/people/employees/${employee}?tab=custody`);
    expect(href({ kind: 'CUSTODY_RETURN_OVERDUE', entity_type: 'CUSTODY_ASSIGNMENT' })).toBeNull();
    expect(href({ kind: 'CUSTODY_REQUEST_WAITING', entity_type: 'CUSTODY_REQUEST' }, true)).toBe('/custody/requests');
    // T-0154 B3: one page of the case for the employee and for who answers him; a closed request on his own page.
    for (const kind of ['CUSTODY_CHARGED', 'CUSTODY_CHARGE_OBJECTED', 'CUSTODY_CHARGE_DECIDED'] as const) {
      expect(href({ kind, entity_type: 'CUSTODY_DAMAGE_CASE', entity_id: 'c1' })).toBe('/custody/damage-cases/c1');
    }
    expect(href({ kind: 'CUSTODY_REQUEST_CLOSED', entity_type: 'CUSTODY_REQUEST' }, true)).toBe('/custody/mine');
    expect(href({ kind: 'CUSTODY_UNACKNOWLEDGED', entity_type: 'CUSTODY_ASSIGNMENT' }, true)).toBe(
      `/people/employees/${employee}?tab=custody`,
    );
    expect(href({ entity_type: 'VIOLATION', entity_id: 'v1' })).toBe('/discipline/violations/v1');
    expect(href({ entity_type: 'EMPLOYEE', entity_id: 'x1' })).toBe('/people/employees/x1');
    expect(href({ entity_type: 'IDENTITY_DOCUMENT' })).toBe(`/people/employees/${employee}?tab=documents`);
    expect(href({ entity_type: 'CONTRACT' })).toBe(`/people/employees/${employee}?tab=contract`);
    expect(href({ entity_type: 'CONTRACT', employee: null })).toBeNull();
    // T-0149: the employee's own month, never the sheet of the entity.
    expect(href({ kind: 'ATTENDANCE_CONFIRMED', entity_type: 'ATTENDANCE_SHEET', params: { period: '2026-11' } })).toBe('/time/attendance?month=2026-11');
    // T-0278: to whoever confirms it: the sheet of that legal entity and month, not his own attendance.
    const sheet = { kind: 'ATTENDANCE_SHEET_REMINDER', entity_type: 'ATTENDANCE_SHEET' } as const;
    expect(href({ ...sheet, params: { period: '2026-11', legal_entity_id: 'le1' } })).toBe('/time/sheet?entity=le1&month=2026-11');
    expect(href({ ...sheet, params: { period: '2026-11' } })).toBe('/time/sheet?month=2026-11');
    // T-0290: to who reviews the last days of a leaver, never to the settlement itself.
    expect(href({ kind: 'SETTLEMENT_SHEET_WAITING', entity_type: 'SETTLEMENT', entity_id: 's1', employee: null })).toBe('/eos/settlements/s1/attendance');
    expect(sentenceKey(notification({ kind: 'SETTLEMENT_SHEET_WAITING', entity_type: 'SETTLEMENT', employee: null }))).toEqual({ key: 'kind.SETTLEMENT_SHEET_WAITING' });
    // T-0184: the schedule and the loan notices go to the employee himself.
    expect(href({ kind: 'SCHEDULE_PUBLISHED', entity_type: 'SCHEDULE' }, true)).toBe('/me/schedule');
    expect(href({ kind: 'LOAN_DISBURSED', entity_type: 'LOAN', entity_id: 'l1' }, true)).toBe('/loans/mine');
    // T-0228: the employee is asked on the question page; whoever requested the loan reads the answer on the loan.
    expect(href({ kind: 'LOAN_CONSENT_ASKED', entity_type: 'LOAN', entity_id: 'l1' })).toBe('/loans/l1/consent');
    expect(href({ kind: 'LOAN_CONSENT_ANSWERED', entity_type: 'LOAN', entity_id: 'l1' })).toBe('/loans/l1');
    // T-0221: the employee reads the reason on his own leave page.
    expect(href({ kind: 'LEAVE_CANCELLED', entity_type: 'LEAVE_REQUEST', entity_id: 'r1' }, true)).toBe('/leave/mine');
    // T-0153: HR reads a change that was not applied in everyone's list; the employee, and every other notice, on his own page.
    const notApplied = notification({ kind: 'LEAVE_CHANGE_NOT_APPLIED', entity_type: 'LEAVE_REQUEST', entity_id: 'r1' });
    expect(notificationHref(notApplied, { readsLeave: true })).toBe('/leave/balances?tab=changes&status=CANCELLED');
    expect(notificationHref(notApplied)).toBe('/leave/mine');
    expect(notificationHref(notification({ kind: 'LEAVE_CHANGED', entity_type: 'LEAVE_REQUEST', entity_id: 'r1' }), { readsLeave: true })).toBe('/leave/mine');
    // T-0207: on the request he reads the reason and that the hours count again.
    expect(href({ kind: 'SHORT_ABSENCE_WITHDRAWN', entity_type: 'APPROVAL_REQUEST', entity_id: 'r2' }, true)).toBe('/requests/r2');
    expect(href({ entity_type: 'SOMETHING_NEW' as Notification['entity_type'] })).toBeNull();
  });

  it('picks the sentence: today vs within N days, violation decision, unknown kind', () => {
    expect(sentenceKey(notification({ kind: 'CONTRACT_ENDING', params: { threshold_days: 0 } }))).toEqual({
      key: 'kind.CONTRACT_ENDING_TODAY',
    });
    expect(sentenceKey(notification({ kind: 'CONTRACT_ENDING', params: { threshold_days: 30 } }))).toEqual({
      key: 'kind.CONTRACT_ENDING',
      counted: { key: 'within', count: 30 },
    });
    expect(sentenceKey(notification({ kind: 'VIOLATION_DECIDED', params: { decision: 'REJECTED' } })).key).toBe(
      'kind.VIOLATION_DECIDED_REJECTED',
    );
    expect(sentenceKey(notification({ kind: 'VIOLATION_NOT_TOLD', params: {} })).key).toBe('kind.VIOLATION_NOT_TOLD');
    expect(sentenceKey(notification({ kind: 'VIOLATION_DECIDED', params: { decision: 'ODD' } })).key).toBe(
      'kind.VIOLATION_DECIDED',
    );
    expect(sentenceKey(notification({ kind: 'LOAN_FORGIVEN', params: { decision: 'CLOSED' } })).key).toBe('kind.LOAN_FORGIVEN');
    expect(sentenceKey(notification({ kind: 'LOAN_FORGIVEN', params: { decision: 'PART' } })).key).toBe('kind.LOAN_FORGIVEN_PART');
    expect(sentenceKey(notification({ kind: 'LOAN_CONSENT_ANSWERED', params: { decision: 'REFUSED' } })).key).toBe('kind.LOAN_CONSENT_ANSWERED_REFUSED');
    expect(sentenceKey(notification({ kind: 'CUSTODY_CHARGE_DECIDED', params: { decision: 'WAIVED' } })).key).toBe('kind.CUSTODY_CHARGE_DECIDED_WAIVED');
    expect(sentenceKey(notification({ kind: 'CUSTODY_CHARGE_DECIDED', params: { decision: 'ODD' } })).key).toBe('kind.CUSTODY_CHARGE_DECIDED');
    expect(sentenceKey(notification({ kind: 'LEAVE_CHANGED', params: { state: 'EXTEND' } })).key).toBe('kind.LEAVE_CHANGED_EXTEND');
    expect(sentenceKey(notification({ kind: 'LEAVE_CHANGE_NOT_APPLIED', params: { state: 'PAYROLL_LOCKED' } })).key).toBe('kind.LEAVE_CHANGE_NOT_APPLIED_PAYROLL_LOCKED');
    expect(sentenceKey(notification({ kind: 'LEAVE_CHANGE_NOT_APPLIED', params: { state: 'ODD' } })).key).toBe('kind.LEAVE_CHANGE_NOT_APPLIED');
    for (const kind of KNOWN_KINDS) expect(sentenceKey(notification({ kind, params: {} })).key).not.toBe('kind.UNKNOWN');
    expect(sentenceKey(notification({ kind: 'BRAND_NEW' as Notification['kind'] })).key).toBe('kind.UNKNOWN');
  });

  it('a charge for a custody item names no day: his time starts when he is told (T-0154)', () => {
    for (const { kind } of [notificationsResources.ar, notificationsResources.en]) expect(kind.CUSTODY_CHARGED).not.toContain('{{');
  });

  it('validates settings like the server and sends lead days largest first', () => {
    expect(
      parseSettings({
        leadDays: ['7', '٣٠', '60'],
        custodyAckDays: '3',
        approvalPendingDays: '5',
        disabledKinds: ['PROBATION_ENDING', 'DOCUMENT_EXPIRING'],
      }),
    ).toEqual({
      ok: true,
      body: {
        lead_days: [60, 30, 7],
        custody_ack_days: 3,
        approval_pending_days: 5,
        disabled_kinds: ['DOCUMENT_EXPIRING', 'PROBATION_ENDING'],
      },
    });
    const bad = parseSettings({ leadDays: ['7', '7', '400', ''], custodyAckDays: '91', approvalPendingDays: '2.5', disabledKinds: [] });
    expect(bad.ok).toBe(false);
    if (bad.ok) return;
    expect(bad.errors.leadDays).toEqual([
      null,
      { code: 'duplicate' },
      { code: 'range', min: 1, max: 365 },
      { code: 'required' },
    ]);
    expect(bad.errors.custodyAckDays).toEqual({ code: 'range', min: 1, max: 90 });
    expect(bad.errors.approvalPendingDays).toEqual({ code: 'range', min: 1, max: 90 });
    const six = parseSettings({ leadDays: ['1', '2', '3', '4', '5', '6'], custodyAckDays: '3', approvalPendingDays: '3', disabledKinds: [] });
    expect(six.ok ? null : six.errors.leadDaysList).toEqual({ code: 'count' });
    expect(
      serverErrors([{ field: 'lead_days[1]', code: 'DUPLICATE' }], {
        leadDays: ['1', '1'],
        custodyAckDays: '',
        approvalPendingDays: '',
        disabledKinds: [],
      })?.leadDays[1],
    ).toEqual({ code: 'duplicate' });
    expect(
      serverErrors([{ field: 'other', code: 'X' }], { leadDays: [], custodyAckDays: '', approvalPendingDays: '', disabledKinds: [] }),
    ).toBeNull();
  });

  it('reads disabled kinds leniently: omitted = none off, unknown or always-on kinds dropped', () => {
    const settings = { lead_days: [30], custody_ack_days: 3, approval_pending_days: 3 };
    expect(draftFrom(settings).disabledKinds).toEqual([]);
    expect(
      draftFrom({ ...settings, disabled_kinds: ['CONTRACT_ENDING', 'BANK_ACCOUNT_CHANGED', 'NEW_KIND' as Notification['kind']] })
        .disabledKinds,
    ).toEqual(['CONTRACT_ENDING']);
  });

  it('opens the profile tab named in the URL', () => {
    expect(initialTab('?tab=documents')).toBe('documents');
    expect(initialTab('?tab=contract')).toBe('contract');
    expect(initialTab('?tab=nope')).toBe('overview');
    expect(initialTab('')).toBe('overview');
  });

  it('caps the badge at 9+', () => {
    expect(badgeText(3)).toBe('3');
    expect(badgeText(12)).toBe('9+');
  });
});

describe('/notifications', () => {
  it('lists unread first with Arabic sentences and links, marks one read, then all read', async () => {
    const { client, db, seen } = mockApi();
    const changed = vi.fn();
    window.addEventListener('datropix:notifications-changed', changed);
    const { user } = renderScreen(<NotificationsPage />, { client, permissions: grantedPermissions([]) });
    expect(await screen.findByRole('heading', { level: 1, name: 'الإشعارات' })).toBeInTheDocument();
    const list = await screen.findByRole('list', { name: 'قائمة الإشعارات' });
    const rows = within(list).getAllByRole('listitem');
    expect(rows).toHaveLength(8);
    expect(rows[0]).toHaveTextContent('طلب الإجازة لـموظف تجريبي بانتظار قرارك.');
    expect(within(rows[0]!).getByRole('link')).toHaveAttribute('href', `/requests/${db.items[0]!.entity_id}`);
    expect(screen.getByRole('link', { name: /تنتهي صلاحية الإقامة لـموظف تجريبي خلال 30 يومًا/ })).toHaveAttribute(
      'href',
      `/people/employees/${db.items[0]!.employee!.id}?tab=documents`,
    );
    expect(screen.getByText(/ينتهي عقد موظف تجريبي خلال 7 أيام/)).toBeInTheDocument();
    expect(screen.getByText(/قسيمة راتب شهر نوفمبر 2026 متاحة الآن/)).toBeInTheDocument();
    expect(screen.getByText(/لم يُؤكَّد استلام عهدة موظف تجريبي منذ 3 أيام/)).toBeInTheDocument();
    expect(screen.getByText('تم اعتماد الجزاء في مخالفة موظف تجريبي.')).toBeInTheDocument();
    expect(seen).toContain('GET /v1/me/notifications?limit=25');

    await user.click(within(rows[0]!).getByRole('button', { name: /^تعليم كمقروء: طلب الإجازة/ }));
    await waitFor(() => expect(db.items[0]!.read).toBe(true));
    expect(within(rows[0]!).queryByRole('button', { name: /تعليم كمقروء/ })).toBeNull();
    expect(changed).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole('button', { name: 'تعليم الكل كمقروء' }));
    await waitFor(() => expect(db.items.every((item) => item.read)).toBe(true));
    expect(screen.queryByRole('button', { name: 'تعليم الكل كمقروء' })).toBeNull();
    expect(await screen.findByText('تم تعليم كل الإشعارات كمقروءة.')).toBeInTheDocument();
    window.removeEventListener('datropix:notifications-changed', changed);
  });

  it('uses every Arabic plural form for the days', async () => {
    const days = [1, 2, 3, 11, 100];
    const db = createNotificationsDb(
      days.map((threshold, index) =>
        notification({
          id: notificationId(100 + index),
          kind: 'PROBATION_ENDING',
          entity_type: 'EMPLOYEE',
          params: { due_date: '2027-01-01', threshold_days: threshold },
        }),
      ),
    );
    const { client } = mockApi(db);
    renderScreen(<NotificationsPage />, { client });
    await screen.findByRole('list', { name: 'قائمة الإشعارات' });
    for (const phrase of ['خلال يوم واحد', 'خلال يومين', 'خلال 3 أيام', 'خلال 11 يومًا', 'خلال 100 يوم']) {
      expect(screen.getByText(new RegExp(`تنتهي فترة تجربة موظف تجريبي ${phrase} \\(`))).toBeInTheDocument();
    }
  });

  it('writes English sentences with English plurals', async () => {
    const { client } = mockApi();
    renderScreen(<NotificationsPage />, { client, locale: 'en' });
    expect(await screen.findByText(/Test Employee's Iqama expires in 30 days/)).toBeInTheDocument();
    expect(screen.getByText(/The leave request for Test Employee is waiting for your decision\./)).toBeInTheDocument();
    expect(screen.getByText(/The payslip for November 2026 is available\./)).toBeInTheDocument();
  });

  it.each([
    ['en', /is in your salary\. Your payslip shows it\./],
    ['ar', /في راتبك\. تفاصيله في قسيمة راتبك\./],
  ] as const)('the notice of an attendance difference says that it is in the salary (%s)', async (locale, words) => {
    const db = createNotificationsDb([notification({ kind: 'ATTENDANCE_DIFFERENCE_ADDED', entity_type: 'ATTENDANCE_SHEET', params: { period: '2026-11' } })]);
    const { client } = mockApi(db);
    renderScreen(<NotificationsPage />, { client, locale });
    expect(await screen.findByText(words)).toBeInTheDocument();
  });

  it.each([
    ['en', 'SALARY_SHEET_RECORDED', 'PAYSLIP', /did not arrive, contact HR\./],
    ['ar', 'SALARY_SHEET_RECORDED', 'PAYSLIP', /فتواصل مع الموارد البشرية\./],
    ['en', 'ATTENDANCE_DIFFERENCE_ADDED', 'ATTENDANCE_SHEET', /is in your salary\. Ask HR/],
    ['ar', 'ATTENDANCE_DIFFERENCE_ADDED', 'ATTENDANCE_SHEET', /في راتبك\. للاستفسار راجع الموارد البشرية\./],
  ] as const)('a notice without a payslip to open sends to HR (%s, %s)', async (locale, kind, entity_type, words) => {
    const row = notification({ kind, entity_type, params: { period: '2026-11', run_id: 'run1', state: 'ASK_HR' } });
    const { client } = mockApi(createNotificationsDb([row]));
    renderScreen(<NotificationsPage />, { client, locale });
    expect(await screen.findByText(words)).toBeInTheDocument();
    expect(screen.queryByText(/payslip|قسيمة/)).toBeNull();
    if (entity_type === 'PAYSLIP') expect(notificationHref(row)).toBeNull();
  });

  it('shows a generic sentence for an unknown kind and a missing employee, never a crash', async () => {
    const db = createNotificationsDb([
      notification({ kind: 'SOMETHING_NEW' as Notification['kind'], entity_type: 'SOMETHING' as Notification['entity_type'] }),
      notification({ id: notificationId(2), kind: 'BANK_ACCOUNT_CHANGED', entity_type: 'EMPLOYEE', employee: null }),
      notification({ id: notificationId(3), kind: 'APPROVAL_WAITING', params: { request_type_code: 'custom_thing' } }),
    ]);
    const { client } = mockApi(db);
    renderScreen(<NotificationsPage />, { client });
    expect(await screen.findByText('لديك إشعار جديد.')).toBeInTheDocument();
    expect(screen.getByText('تم تغيير الحساب البنكي (الآيبان) لـموظف غير معروف.')).toBeInTheDocument();
    expect(screen.getByText('طلب لـموظف تجريبي بانتظار قرارك.')).toBeInTheDocument();
  });

  it('a reminder names the limit of the step when there is one, and opens the request (T-0206)', async () => {
    const reminder = (n: number, params: Over['params']): Over => ({ id: notificationId(n), kind: 'APPROVAL_REMINDER', entity_type: 'APPROVAL_REQUEST', params });
    const items = [
      notification(reminder(1, { request_type_code: 'leave', due_date: '2026-12-20', pending_days: 3 })),
      notification(reminder(2, { request_type_code: 'leave', pending_days: 0 })),
      notification(reminder(3, { request_type_code: 'payroll_run', period: '2026-11' })),
    ];
    const { client } = mockApi(createNotificationsDb(items));
    renderScreen(<NotificationsPage />, { client });
    expect(await screen.findByText(/^تذكير: طلب الإجازة لـموظف تجريبي ما زال بانتظار قرارك\. موعد القرار .*20 ديسمبر 2026/)).toBeInTheDocument();
    expect(screen.getByText('تذكير: طلب الإجازة لـموظف تجريبي ما زال بانتظار قرارك.')).toBeInTheDocument();
    expect(screen.getByText('تذكير: مسير رواتب نوفمبر 2026 ما زال بانتظار قرارك.')).toBeInTheDocument();
    expect(notificationHref(items[0]!)).toBe(`/requests/${items[0]!.entity_id}`);
  });

  it('tells the absent approver what became of his step, and sends him to the request (T-0206)', async () => {
    const taken = (n: number, decision: string, request_type_code = 'leave', names: Over = {}) =>
      notification({ id: notificationId(n), kind: 'APPROVAL_STEP_TAKEN', entity_type: 'APPROVAL_REQUEST', params: { request_type_code, decision, period: '2026-11' }, ...names });
    const actor = { id: 'a1', employee_code: 'E1', full_name_ar: 'منى سالم', full_name_en: 'Mona Salem' };
    const given_to = { id: 'a2', employee_code: 'E2', full_name_ar: 'فهد ناصر', full_name_en: 'Fahd Nasser' };
    const named = [
      taken(6, 'HANDED_OVER', 'leave', { actor, given_to }),
      taken(7, 'HANDED_OVER', 'leave', { actor }),
      taken(8, 'HANDED_OVER', 'payroll_run', { given_to }),
      taken(9, 'APPROVED', 'payroll_run', { actor }),
      taken(10, 'NEW_CODE', 'leave', { actor, given_to }),
    ];
    const { client } = mockApi(createNotificationsDb([taken(1, 'HANDED_OVER'), taken(2, 'APPROVED'), taken(3, 'REJECTED'), taken(4, 'RETURNED', 'payroll_run'), taken(5, 'NEW_CODE'), ...named]));
    renderScreen(<NotificationsPage />, { client });
    // A delegate reads no names and may no longer open the request: nothing is promised.
    expect(await screen.findByText('أُعطيت خطوة كانت تنتظرك لشخص آخر: طلب الإجازة لـموظف تجريبي. السبب في الطلب، إن كان مفتوحًا لك.')).toBeInTheDocument();
    expect(screen.getByText(/^اعتُمدت خطوة كانت تنتظرك بدلًا عنك: طلب الإجازة/)).toBeInTheDocument();
    expect(screen.getByText(/^رُفض بدلًا عنك: /)).toBeInTheDocument();
    expect(screen.getByText(/^أُعيد للتعديل بدلًا عنك: مسير رواتب نوفمبر 2026/)).toBeInTheDocument();
    expect(screen.getByText(/^تصرّف شخص آخر في خطوة كانت تنتظرك: /)).toBeInTheDocument();
    expect(screen.getByText('أُعطيت خطوتك إلى فهد ناصر بقرار من منى سالم: طلب الإجازة لـموظف تجريبي. السبب في الطلب.')).toBeInTheDocument();
    expect(screen.getByText(/^أُعطيت خطوتك لشخص آخر بقرار من منى سالم: /)).toBeInTheDocument();
    expect(screen.getByText(/^أُعطيت خطوتك إلى فهد ناصر: مسير رواتب نوفمبر 2026/)).toBeInTheDocument();
    expect(screen.getByText(/^اعتُمدت خطوتك بدلًا عنك بقرار من منى سالم: مسير رواتب/)).toBeInTheDocument();
    expect(screen.getByText(/^تصرّف منى سالم في خطوتك: /)).toBeInTheDocument();
  });

  it('writes the four punch reminders and sends the employee to his own page, never his HR profile (T-0265)', async () => {
    const reminder = (n: number, state: string | null) =>
      notification({ id: notificationId(n), kind: 'PUNCH_REMINDER', entity_type: 'EMPLOYEE', entity_id: 'e1', employee: null, params: { state, due_date: '2027-01-11' } });
    const items = [reminder(1, 'BEFORE_START'), reminder(2, 'BEFORE_LATE'), reminder(3, 'BEFORE_END'), reminder(4, 'AFTER_END'), reminder(5, 'NEW_STATE')];
    expect(items.map((item) => sentenceKey(item).key)).toEqual([
      'kind.PUNCH_REMINDER_BEFORE_START',
      'kind.PUNCH_REMINDER_BEFORE_LATE',
      'kind.PUNCH_REMINDER_BEFORE_END',
      'kind.PUNCH_REMINDER_AFTER_END',
      'kind.PUNCH_REMINDER',
    ]);
    const arabic = renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client });
    for (const name of [
      /^تذكير: يبدأ دوامك ليوم .*2027.* قريبًا، ولم تسجّل حضورك بعد\./,
      /^تذكير: لم تسجّل حضورك ليوم .*2027.*، ومهلة السماح تنتهي قريبًا\. بعدها يُحسب عليك تأخير\./,
      /^تذكير: ينتهي دوامك ليوم .*2027.* قريبًا\. لا تنسَ تسجيل انصرافك\./,
      /^انتهى دوامك ليوم .*2027.* ولم تسجّل انصرافك\./,
      /^تذكير بتسجيل حضورك أو انصرافك ليوم .*2027/,
    ]) {
      expect(await screen.findByRole('link', { name })).toHaveAttribute('href', '/me');
    }
    arabic.unmount();
    renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client, locale: 'en' });
    expect(await screen.findByRole('link', { name: /^Your shift of .*2027.* has ended and you have not checked out\./ })).toBeInTheDocument();
  });

  it('a salary change that a colleague tells of: the day only, to the history; about his own pay without a link (T-0280)', async () => {
    const told = (n: number, state: string | null) =>
      notification({ id: notificationId(n), kind: 'SALARY_CHANGED', entity_type: 'EMPLOYEE', entity_id: 'e1', params: { state, due_date: '2027-01-01' } });
    const items = [told(1, null), told(2, 'OWN')];
    expect(items.map((item) => notificationHref(item))).toEqual(['/people/employees/e1?tab=history', null]);
    renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client });
    expect(await screen.findByRole('link', { name: /^تغيّر راتب .+ من .*2027/ })).toHaveAttribute('href', '/people/employees/e1?tab=history');
    expect(screen.getByText(/^تغيّر راتبك من .*2027.*للتفاصيل راجع الموارد البشرية\./).closest('a')).toBeNull();
  });

  it('approved flight tickets that somebody cancelled: the year, and the way to the request (T-0297)', async () => {
    const items = [notification({ id: notificationId(1), kind: 'FLIGHT_TICKET_WITHDRAWN', entity_type: 'APPROVAL_REQUEST', entity_id: 'r1', params: { period: '2027' } })];
    renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client });
    expect(await screen.findByRole('link', { name: /^أُلغيت تذاكر طيرانك المعتمدة لسنة 2027\./ })).toHaveAttribute('href', '/requests/r1');
  });

  it('says why a waiting request was closed when the roster removed its shift, and opens the request (T-0262 S3)', async () => {
    const closed = (n: number, request_type_code: string) =>
      notification({ id: notificationId(n), kind: 'REQUEST_CLOSED_SHIFT_REMOVED', entity_type: 'APPROVAL_REQUEST', entity_id: `r${n}`, params: { request_type_code, due_date: '2027-01-11' } });
    const items = [closed(1, 'overtime_request'), closed(2, 'short_absence')];
    const arabic = renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client });
    const overtime = await screen.findByRole('link', {
      name: /^أُغلق طلب العمل الإضافي لـموظف تجريبي ليوم .*2027.* دون قرار، لأن دوام ذلك اليوم أُزيل أو تغيّر في الجدول\. إن بقيت الحاجة إليه فقدّم طلبًا جديدًا\.$/,
    });
    expect(overtime).toHaveAttribute('href', '/requests/r1');
    expect(screen.getByRole('link', { name: /^أُغلق طلب الاستئذان لـموظف تجريبي ليوم / })).toHaveAttribute('href', '/requests/r2');
    arabic.unmount();
    renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client, locale: 'en' });
    expect(await screen.findByRole('link', { name: /^The overtime request for Test Employee on .*2027.* was closed without a decision, because the shift of that day was removed or changed in the roster\./ })).toBeInTheDocument();
  });

  describe('payroll run (T-0191)', () => {
    const KINDS = ['APPROVAL_WAITING', 'REQUEST_APPROVED', 'REQUEST_REJECTED', 'APPROVAL_PENDING_LONG'] as const;
    const legal_entity = { id: 'le1', name_ar: 'شركة المثال للتجارة', name_en: 'Example Trading Co.' };
    const payroll = (over: Over) => ({ ...over, params: { request_type_code: 'payroll_run', pending_days: 3, ...over.params } });
    const month = { period: '2026-11' };

    async function sentences(over: Over, locale: 'ar' | 'en') {
      const items = KINDS.map((kind, index) => notification({ ...payroll(over), id: notificationId(300 + index), kind }));
      const { client } = mockApi(createNotificationsDb(items));
      const view = renderScreen(<NotificationsPage />, { client, locale });
      const list = await screen.findByRole('list');
      const texts = within(list).getAllByRole('listitem').map((row) => row.textContent);
      view.unmount();
      for (const text of texts) expect(text).not.toMatch(/غير معروف|unknown|\{\{/);
      return texts;
    }

    it.each([
      ['month and entity', { employee: null, legal_entity, params: month }, 'مسير رواتب نوفمبر 2026 لـشركة المثال للتجارة', 'The November 2026 payroll run for Example Trading Co.'],
      ['month only', { employee: null, params: month }, 'مسير رواتب نوفمبر 2026', 'The November 2026 payroll run'],
      ['entity only', { employee: null, legal_entity }, 'مسير رواتب لـشركة المثال للتجارة', 'The payroll run for Example Trading Co.'],
      ['written before: the employee is its sender', {}, 'مسير رواتب مُرسَل من موظف تجريبي', 'The payroll run sent by Test Employee'],
      ['written before, the sender is gone', { employee: null }, 'مسير رواتب', 'The payroll run'],
    ] as Array<[string, Over, string, string]>)('%s, in Arabic and English', async (_, over, ar, en) => {
      const arabic = await sentences(over, 'ar');
      [`${ar} بانتظار قرارك.`, `تمت الموافقة على ${ar}.`, `تم رفض ${ar}.`, `${ar} بانتظار القرار منذ 3 أيام.`].forEach((text, index) =>
        expect(arabic[index]).toContain(text),
      );
      const english = await sentences(over, 'en');
      [`${en} is waiting for your decision.`, `${en} was approved.`, `${en} was rejected.`, `${en} has been waiting for a decision for 3 days.`].forEach(
        (text, index) => expect(english[index]).toContain(text),
      );
    });
  });

  it.each([
    ['ar', 'كشف حضور شركة المثال لشهر نوفمبر 2026 ينتظر تأكيدك، والرواتب تنتظره.', 'كشف الحضور لشهر نوفمبر 2026 ينتظر تأكيدك، والرواتب تنتظره.'],
    ['en', 'The attendance sheet of Example Co. for November 2026 is waiting for you to confirm it. Payroll is waiting for it.', 'The attendance sheet for November 2026 is waiting for you to confirm it. Payroll is waiting for it.'],
  ] as const)('the attendance sheet that payroll waits for names whose it is, and opens that sheet (T-0278, %s)', async (locale, named, plain) => {
    const reminder = { kind: 'ATTENDANCE_SHEET_REMINDER', entity_type: 'ATTENDANCE_SHEET', employee: null } as const;
    const items = [
      notification({ ...reminder, id: 'n1', legal_entity: { id: 'le1', name_ar: 'شركة المثال', name_en: 'Example Co.' }, params: { period: '2026-11', legal_entity_id: 'le1' } }),
      // Its legal entity could not be read.
      notification({ ...reminder, id: 'n2', params: { period: '2026-11', legal_entity_id: 'le1' } }),
    ];
    renderScreen(<NotificationsPage />, { client: mockApi(createNotificationsDb(items)).client, locale });
    for (const text of [named, plain]) {
      expect(await screen.findByRole('link', { name: (name) => name.startsWith(text) })).toHaveAttribute('href', '/time/sheet?entity=le1&month=2026-11');
    }
  });

  it('pages with "show more" and filters unread in the URL', async () => {
    const many = Array.from({ length: 30 }, (_, index) =>
      notification({ id: notificationId(200 + index), read: index >= 28 }),
    );
    const { client, seen } = mockApi(createNotificationsDb(many));
    const { user } = renderScreen(<NotificationsPage />, { client });
    const list = await screen.findByRole('list', { name: 'قائمة الإشعارات' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(25);
    await user.click(screen.getByRole('button', { name: 'عرض المزيد' }));
    await waitFor(() => expect(within(list).getAllByRole('listitem')).toHaveLength(30));
    expect(seen).toContain('GET /v1/me/notifications?limit=25&cursor=25');
    expect(screen.queryByRole('button', { name: 'عرض المزيد' })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'غير المقروءة' }));
    expect(window.location.search).toBe('?unread=1');
    await waitFor(() => expect(seen).toContain('GET /v1/me/notifications?limit=25&unread_only=true'));
    expect(screen.getByRole('button', { name: 'غير المقروءة' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('has designed empty and error states', async () => {
    const { client } = mockApi(createNotificationsDb([]));
    renderScreen(<NotificationsPage />, { client });
    expect(await screen.findByText('لا توجد إشعارات')).toBeInTheDocument();

    const failing = mockApi(createNotificationsDb(), [
      http.get('*/v1/me/notifications', () =>
        HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'req-1', details: [] } }, { status: 500 }),
      ),
    ]);
    renderScreen(<NotificationsPage />, { client: failing.client });
    expect(await screen.findByRole('button', { name: /إعادة المحاولة/ })).toBeInTheDocument();
  });
});

describe('bell', () => {
  function hidden(value: boolean) {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => value });
    document.dispatchEvent(new Event('visibilitychange'));
  }

  afterEach(() => {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => false });
  });

  it('shows the unread count and the latest items; choosing one marks it read and opens it', async () => {
    const { client, db } = mockApi();
    window.history.replaceState(null, '', '/');
    const { user } = renderScreen(<NotificationBell />, { client });
    const bell = await screen.findByRole('button', { name: 'الإشعارات، غير المقروءة: 4' });
    expect(bell).toHaveTextContent('4');
    await user.click(bell);
    const menu = await screen.findByRole('menu');
    expect(await within(menu).findByText('آخر الإشعارات')).toBeInTheDocument();
    const first = await within(menu).findByRole('menuitem', { name: /طلب الإجازة لـموظف تجريبي بانتظار قرارك/ });
    await user.click(first);
    await waitFor(() => expect(db.items[0]!.read).toBe(true));
    expect(window.location.pathname).toBe(`/requests/${db.items[0]!.entity_id}`);
    expect(await screen.findByRole('button', { name: 'الإشعارات، غير المقروءة: 3' })).toBeInTheDocument();
  });

  it('marks all read from the menu and links to the full page', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<NotificationBell />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Notifications, unread: 4' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Mark all as read' }));
    await waitFor(() => expect(db.items.every((item) => item.read)).toBe(true));
    expect(screen.getByRole('menuitem', { name: 'View all notifications' })).toHaveAttribute('href', '/notifications');
    expect(screen.queryByRole('menuitem', { name: 'Mark all as read' })).toBeNull();
    await user.keyboard('{Escape}');
    expect(await screen.findByRole('button', { name: 'Notifications' })).toBeInTheDocument();
  });

  it('polls every minute while visible, pauses while hidden, stops on 403', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { client, seen } = mockApi();
    const i18n = createI18n();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AppProviders i18n={i18n} apiClient={client}>
        {children}
      </AppProviders>
    );
    const count = () => seen.filter((line) => line.includes('unread-count')).length;
    const { result, unmount } = renderHook(() => useUnreadCount(), { wrapper });
    await waitFor(() => expect(result.current).toBe(4));
    expect(count()).toBe(1);
    await act(() => vi.advanceTimersByTimeAsync(UNREAD_POLL_MS));
    expect(count()).toBe(2);

    act(() => hidden(true));
    await act(() => vi.advanceTimersByTimeAsync(UNREAD_POLL_MS * 3));
    expect(count()).toBe(2);
    act(() => hidden(false));
    await waitFor(() => expect(count()).toBe(3));
    unmount();

    const denied = mockApi(createNotificationsDb(), [
      http.get('*/v1/me/notifications/unread-count', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    const deniedWrapper = ({ children }: { children: ReactNode }) => (
      <AppProviders i18n={i18n} apiClient={denied.client}>
        {children}
      </AppProviders>
    );
    const deniedCount = () => denied.seen.filter((line) => line.includes('unread-count')).length;
    const second = renderHook(() => useUnreadCount(), { wrapper: deniedWrapper });
    await waitFor(() => expect(deniedCount()).toBe(1));
    await act(() => vi.advanceTimersByTimeAsync(UNREAD_POLL_MS * 5));
    expect(deniedCount()).toBe(1);
    expect(second.result.current).toBe('forbidden');
    second.unmount();
  });

  it('hides the bell when the user may not read his notifications (403)', async () => {
    const { client } = mockApi(createNotificationsDb(), [
      http.get('*/v1/me/notifications/unread-count', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    renderScreen(<NotificationBell />, { client });
    // Shown while the count is unknown, gone once the server answers 403.
    expect(screen.getByRole('button', { name: 'الإشعارات' })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('button', { name: 'الإشعارات' })).toBeNull());
  });
});

describe('alert settings', () => {
  const HR = grantedPermissions([PERMISSION.settingsRead, PERMISSION.settingsUpdate]);

  it('is denied without the settings permission (no call made)', async () => {
    const { client, seen } = mockApi();
    renderScreen(<AlertSettingsPage />, { client, permissions: grantedPermissions([]) });
    expect(await screen.findByRole('heading', { level: 1, name: 'إعدادات التنبيهات' })).toBeInTheDocument();
    expect(screen.getByText("لا تملك صلاحية لعرض هذه الصفحة")).toBeInTheDocument();
    expect(seen.filter((line) => line.includes('/v1/alerts/settings'))).toHaveLength(0);
  });

  it('is read-only with read permission alone', async () => {
    const { client } = mockApi();
    renderScreen(<AlertSettingsPage />, { client, permissions: grantedPermissions([PERMISSION.settingsRead]) });
    // HR reads; only platform.settings.update (the owner) changes: no Save that would end in a 403.
    expect(await screen.findByText('لديك صلاحية العرض فقط؛ يغيّر هذه الإعدادات مالك الشركة.')).toBeInTheDocument();
    expect(screen.getByLabelText(/^عدد الأيام رقم 1/)).toBeDisabled();
    expect(screen.getByRole('switch', { name: 'قرب نهاية العقود' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'حفظ الإعدادات' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'إضافة موعد تنبيه' })).toBeNull();
  });

  it('validates, then saves lead days and waits', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<AlertSettingsPage />, { client, permissions: HR });
    const first = await screen.findByLabelText(/^عدد الأيام رقم 1/);
    expect(first).toHaveValue('60');
    // With platform.settings.update (owner): editable, no read-only line.
    expect(first).toBeEnabled();
    expect(screen.queryByText(/مالك الشركة/)).toBeNull();
    await user.clear(screen.getByLabelText(/^عدد الأيام رقم 2/));
    await user.type(screen.getByLabelText(/^عدد الأيام رقم 2/), '60');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('هذه القيمة مكرّرة.')).toBeInTheDocument();
    expect(db.settings.lead_days).toEqual([60, 30, 7]);

    await user.clear(screen.getByLabelText(/^عدد الأيام رقم 2/));
    await user.type(screen.getByLabelText(/^عدد الأيام رقم 2/), '14');
    await user.click(screen.getByRole('button', { name: 'إضافة موعد تنبيه' }));
    await user.type(screen.getByLabelText(/^عدد الأيام رقم 4/), '90');
    await user.click(screen.getByRole('button', { name: 'حذف عدد الأيام رقم 3' }));
    const custody = screen.getByLabelText(/تنبيه العهدة غير المؤكَّدة/);
    await user.clear(custody);
    await user.type(custody, '5');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('تم حفظ إعدادات التنبيهات.')).toBeInTheDocument();
    expect(db.settings).toEqual({ lead_days: [90, 60, 14], custody_ack_days: 5, approval_pending_days: 3, disabled_kinds: [] });
    expect(screen.getByLabelText(/^عدد الأيام رقم 1/)).toHaveValue('90');
  });

  it('switches daily-scan alerts off and on; the bank-account alert stays on with its reason', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<AlertSettingsPage />, { client, permissions: HR });
    const contract = await screen.findByRole('switch', { name: 'قرب نهاية العقود' });
    expect(contract).toBeChecked();
    expect(screen.getAllByRole('switch')).toHaveLength(6);
    const bank = screen.getByRole('switch', { name: 'تغيير الحساب البنكي لموظف' });
    expect(bank).toBeChecked();
    expect(bank).toBeDisabled();
    expect(bank).toHaveAccessibleDescription(/مفعّل دائمًا/);

    await user.click(contract);
    await user.click(screen.getByRole('switch', { name: 'طلبات تأخر اعتمادها' }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('تم حفظ إعدادات التنبيهات.')).toBeInTheDocument();
    expect(db.settings.disabled_kinds).toEqual(['CONTRACT_ENDING', 'APPROVAL_PENDING_LONG']);
    expect(screen.getByRole('switch', { name: 'قرب نهاية العقود' })).not.toBeChecked();

    // Back on: an empty list is sent, so the change is saved.
    await user.click(screen.getByRole('switch', { name: 'قرب نهاية العقود' }));
    await user.click(screen.getByRole('switch', { name: 'طلبات تأخر اعتمادها' }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(db.settings.disabled_kinds).toEqual([]));
  });

  it('read-only users see the switches disabled', async () => {
    const db = createNotificationsDb();
    db.settings = { ...db.settings, disabled_kinds: ['DOCUMENT_EXPIRING'] };
    const { client } = mockApi(db);
    renderScreen(<AlertSettingsPage />, { client, permissions: grantedPermissions([PERMISSION.settingsRead]) });
    const documents = await screen.findByRole('switch', { name: 'قرب انتهاء المستندات' });
    expect(documents).not.toBeChecked();
    expect(documents).toBeDisabled();
  });

  it('shows the server field errors', async () => {
    const { client } = mockApi(createNotificationsDb(), [
      http.put('*/v1/alerts/settings', () =>
        HttpResponse.json(
          {
            error: {
              code: 'VALIDATION_FAILED',
              message: 'x',
              request_id: null,
              details: [{ field: 'approval_pending_days', code: 'OUT_OF_RANGE' }],
            },
          },
          { status: 422 },
        ),
      ),
    ]);
    const { user } = renderScreen(<AlertSettingsPage />, { client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Save settings' }));
    expect(await screen.findByText('Enter a whole number from 1 to 90.')).toBeInTheDocument();
  });
});

describe('e-mail delivery failing (T-0173 E10, spec 17 §5.7)', () => {
  const LOG_FAILED = '/admin/email/log?status=FAILED';
  const EMAIL_SETTINGS = '/admin/email';
  const failing = (state: string | null) =>
    notification({ kind: 'EMAIL_DELIVERY_FAILING', entity_type: 'EMAIL_SENDING', employee: null, params: { state } });

  it('picks the sign-in sentence for AUTH_FAILED and the general one for any other state', () => {
    expect(sentenceKey(failing('AUTH_FAILED'))).toEqual({ key: 'kind.EMAIL_DELIVERY_FAILING_AUTH' });
    expect(sentenceKey(failing('FAILING'))).toEqual({ key: 'kind.EMAIL_DELIVERY_FAILING' });
    // A state this build does not know (a newer server) still reads as mail failing, never the generic sentence.
    expect(sentenceKey(failing('SOMETHING_NEW'))).toEqual({ key: 'kind.EMAIL_DELIVERY_FAILING' });
    expect(sentenceKey(failing(null))).toEqual({ key: 'kind.EMAIL_DELIVERY_FAILING' });
  });

  it('links AUTH_FAILED to the e-mail settings, any other state to the failed mails, only for who may open them', () => {
    expect(notificationHref(failing('FAILING'), { managesEmail: true })).toBe(LOG_FAILED);
    expect(notificationHref(failing('SOMETHING_NEW'), { managesEmail: true })).toBe(LOG_FAILED);
    expect(notificationHref(failing(null), { managesEmail: true })).toBe(LOG_FAILED);
    expect(notificationHref(failing('AUTH_FAILED'), { managesEmail: true })).toBe(EMAIL_SETTINGS);
    expect(notificationHref(failing('FAILING'))).toBeNull();
    expect(notificationHref(failing('AUTH_FAILED'), { managesCustody: true })).toBeNull();
  });

  it('never promises "now": the notice can come hours after the failures began (q790-4)', () => {
    for (const { kind } of [notificationsResources.ar, notificationsResources.en]) {
      for (const line of [kind.EMAIL_DELIVERY_FAILING, kind.EMAIL_DELIVERY_FAILING_AUTH]) {
        expect(line).not.toMatch(/الآن|حالياً|حاليًا|\bnow\b|currently/i);
        expect(line).not.toContain('{{');
      }
    }
    // AUTH_FAILED sends the reader to the e-mail settings, where the sign-in is fixed.
    expect(notificationsResources.ar.kind.EMAIL_DELIVERY_FAILING_AUTH).toContain('إعدادات البريد');
    expect(notificationsResources.en.kind.EMAIL_DELIVERY_FAILING_AUTH).toContain('e-mail settings');
  });

  it('lists both states in Arabic with their links for HR', async () => {
    const { client } = mockApi(createNotificationsDb(emailFailingNotifications()));
    renderScreen(<NotificationsPage />, { client, permissions: grantedPermissions([EMAIL_MANAGE]) });
    const general = await screen.findByRole('link', { name: /^تعذّر إرسال بعض رسائل البريد\. الإشعارات داخل النظام تصل كالمعتاد/ });
    expect(general).toHaveAttribute('href', LOG_FAILED);
    const auth = screen.getByRole('link', { name: /^توقف إرسال البريد: رفض الخادم بيانات الدخول\. حدّث كلمة المرور في إعدادات البريد\.$/ });
    expect(auth).toHaveAttribute('href', EMAIL_SETTINGS);
  });

  it('shows the sentence without a link to a reader who cannot open the mail log', async () => {
    const { client } = mockApi(createNotificationsDb(emailFailingNotifications()));
    renderScreen(<NotificationsPage />, { client, permissions: grantedPermissions([]), locale: 'en' });
    expect(
      await screen.findByText('E-mail sending is paused: the server refused the sign-in. Update the password in the e-mail settings.'),
    ).toBeInTheDocument();
    expect(screen.getByText(/^Some e-mails could not be sent\./)).toBeInTheDocument();
    expect(screen.queryAllByRole('link').filter((link) => link.getAttribute('href')?.startsWith('/admin/email'))).toEqual([]);
  });

  it('the bell opens the e-mail settings for HR on AUTH_FAILED, and the full list for anyone else', async () => {
    const { client, db } = mockApi(createNotificationsDb(emailFailingNotifications()));
    window.history.replaceState(null, '', '/');
    const { user, unmount } = renderScreen(<NotificationBell />, { client, permissions: grantedPermissions([EMAIL_MANAGE]), locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Notifications, unread: 2' }));
    await user.click(await screen.findByRole('menuitem', { name: /E-mail sending is paused/ }));
    await waitFor(() => expect(db.items[1]!.read).toBe(true));
    expect(`${window.location.pathname}${window.location.search}`).toBe(EMAIL_SETTINGS);
    unmount();

    window.history.replaceState(null, '', '/');
    const other = renderScreen(<NotificationBell />, { client, permissions: grantedPermissions([]), locale: 'en' });
    await other.user.click(await screen.findByRole('button', { name: 'Notifications, unread: 1' }));
    await other.user.click(await screen.findByRole('menuitem', { name: /Some e-mails could not be sent/ }));
    await waitFor(() => expect(db.items[0]!.read).toBe(true));
    expect(window.location.pathname).toBe('/notifications');
  });
});

describe('a notice of an approval path (T-0236)', () => {
  const told = { kind: 'REQUEST_APPROVED', employee: null, params: { request_type_code: 'leave' } } as const;
  const withNotice = (over: Over) => {
    const db = createNotificationsDb();
    db.items = [notification({ ...told, ...over })];
    return mockApi(db).client;
  };

  it('names nobody, and shows what the company wrote under it, in the page and in the bell', async () => {
    const client = withNotice({ message: { text_ar: 'سلّم أعمالك قبل الإجازة.', text_en: 'Hand over your work.' } });
    const page = renderScreen(<NotificationsPage />, { client, locale: 'ar' });
    expect(await screen.findByText('سلّم أعمالك قبل الإجازة.')).toBeInTheDocument();
    expect(screen.getByText(/^تمت الموافقة على [^{]*\.$/)).not.toHaveTextContent('غير معروف');
    page.unmount();
    const { user } = renderScreen(<NotificationBell />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: /Notifications/ }));
    expect(await screen.findByText('Hand over your work.')).toBeInTheDocument();
  });

  it('a text in one language is shown to everybody', async () => {
    renderScreen(<NotificationsPage />, { client: withNotice({ message: { text_ar: 'سلّم أعمالك.', text_en: null } }), locale: 'en' });
    expect(await screen.findByText('سلّم أعمالك.')).toBeInTheDocument();
  });
});
