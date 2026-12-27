import { notificationsResources } from '@datropix/i18n/notifications';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import {
  type EmailDb,
  MOCK_MEMBER_IDS,
  MOCK_SMTP,
  configuredEmailDb,
  createEmailHandlers,
  demoEmailLog,
  mockMail,
} from '@/mocks/emailHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { EMAIL_MANAGE, type EmailLogEntry, type EmailSuppression } from './emailApi';
import { EmailLogPage } from './EmailLogPage';
import {
  EMAIL_STATUSES,
  KNOWN_RESULTS,
  NO_LOG_FILTERS,
  explainDelivery,
  logFiltersFromSearch,
  mayResend,
  reasonKey,
  resendMustWait,
  sendingKeyOf,
  resendRefusal,
  suppressedMembers,
  suppressionRefusal,
  toLogQuery,
  validateLogFilters,
} from './emailLogModel';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([EMAIL_MANAGE]);

function mockApi(db: EmailDb, extra: RequestHandler[] = []) {
  const seen: string[] = [];
  const spy = http.all('*', ({ request }) => {
    const url = new URL(request.url);
    seen.push(`${request.method} ${url.pathname}${url.search}`);
  });
  return { client: createMockApiClient([spy, ...extra, ...createEmailHandlers(db)]), db, seen };
}

function entry(over: Partial<EmailLogEntry> & Pick<EmailLogEntry, 'status'>): EmailLogEntry {
  return { ...mockMail(over), resendable: false, ...over };
}

const failure = (code: string, details: Array<{ field: string; code: string }> = []) => ({ kind: 'error' as const, code, requestId: null, details });

/** The log card of a person's mail with this status text. */
async function mailOf(name: string, status: string) {
  const list = await screen.findByRole('region', { name: 'الرسائل' });
  return waitFor(() => {
    const row = within(list)
      .queryAllByRole('listitem')
      .find((one) => within(one).queryByRole('heading', { level: 3, name: new RegExp(name) }) && within(one).queryByText(status));
    if (!row) throw new Error(`no mail of ${name} with ${status}`);
    return row;
  });
}

describe('mail log model', () => {
  it('explains every state in plain words, with the retry time and the last refusal', () => {
    expect(explainDelivery(entry({ status: 'QUEUED' }))).toEqual([{ key: 'log.explain.queued' }]);
    expect(explainDelivery(entry({ status: 'QUEUED', last_result: 'TEMPORARY_REFUSAL', next_attempt_at: '2026-12-26T10:05:00Z' }))).toEqual([
      { key: 'reason.TEMPORARY_REFUSAL' },
      { key: 'log.explain.retry_at', at: '2026-12-26T10:05:00Z' },
    ]);
    expect(explainDelivery(entry({ status: 'SENDING' }))).toEqual([{ key: 'log.explain.sending' }]);
    expect(explainDelivery(entry({ status: 'SENT', sent_at: '2026-12-26T10:00:00Z' }))).toEqual([{ key: 'log.explain.sent_at', at: '2026-12-26T10:00:00Z' }]);
    expect(explainDelivery(entry({ status: 'FAILED', last_result: 'TEMPORARY_REFUSAL' }))).toEqual([{ key: 'reason.TEMPORARY_REFUSAL_LAST' }]);
    expect(explainDelivery(entry({ status: 'FAILED', last_result: 'AUTH_FAILED' }))).toEqual([{ key: 'reason.AUTH_FAILED' }]);
    expect(explainDelivery(entry({ status: 'FAILED', last_result: 'SOMETHING_NEW' }))).toEqual([{ key: 'reason.unknown' }]);
    expect(explainDelivery(entry({ status: 'OUTCOME_UNKNOWN', last_result: 'WORKER_STOPPED' }))).toEqual([
      { key: 'reason.WORKER_STOPPED' },
      { key: 'log.explain.unknown_help' },
    ]);
    expect(explainDelivery(entry({ status: 'OUTCOME_UNKNOWN', last_result: 'CONNECTION_LOST' }))[1]).toEqual({ key: 'log.explain.unknown_help' });
    expect(explainDelivery(entry({ status: 'SKIPPED', last_result: 'NOT_ACTIVE' }))).toEqual([{ key: 'reason.NOT_ACTIVE' }]);
    expect(explainDelivery(entry({ status: 'SUPPRESSED' }))).toEqual([{ key: 'reason.ADDRESS_SUPPRESSED' }]);
    expect(reasonKey(null)).toBe('reason.unknown');
  });

  it('has an Arabic and an English sentence for every result code and status', () => {
    for (const locale of ['ar', 'en'] as const) {
      const email = notificationsResources[locale].email as unknown as {
        reason: Record<string, string>;
        log: Record<string, string>;
      };
      for (const code of [...KNOWN_RESULTS, 'TEMPORARY_REFUSAL_LAST', 'unknown']) expect(email.reason[code], `${locale} ${code}`).toBeTruthy();
      for (const status of EMAIL_STATUSES) expect(email.log[`status_${status}`], `${locale} ${status}`).toBeTruthy();
    }
  });

  it('offers "send again" only where the server allows it, never for a test mail', () => {
    expect(mayResend(entry({ status: 'FAILED', resendable: true }))).toBe(true);
    expect(mayResend(entry({ status: 'OUTCOME_UNKNOWN', resendable: true }))).toBe(true);
    expect(mayResend(entry({ status: 'FAILED', resendable: false }))).toBe(false);
    expect(mayResend(entry({ status: 'FAILED', purpose: 'TEST', resendable: true }))).toBe(false);
    expect(mayResend(entry({ status: 'SENT', resendable: true }))).toBe(false);
  });

  it('holds "send again" while sending is paused, off or has no server (the new mail would end at once)', () => {
    const on = configuredEmailDb();
    const settingsOf = (db: EmailDb) => ({ enabled: db.enabled, smtp: db.smtp }) as unknown as Parameters<typeof sendingKeyOf>[0];
    expect(sendingKeyOf(settingsOf(on))).toBeNull();
    expect(sendingKeyOf(settingsOf({ ...on, smtp: { ...MOCK_SMTP, transport_state: 'AUTH_FAILED' } }))).toBe('paused');
    expect(sendingKeyOf(settingsOf({ ...on, smtp: null }))).toBe('no_server');
    expect(sendingKeyOf(settingsOf({ ...on, enabled: false }))).toBe('off');
    expect(sendingKeyOf(settingsOf({ ...on, smtp: { ...MOCK_SMTP, transport_state: 'UNREACHABLE' } }))).toBe('unreachable');
    expect(['paused', 'no_server', 'off'].every((key) => resendMustWait(key as 'paused'))).toBe(true);
    expect(resendMustWait('unreachable')).toBe(false);
    expect(resendMustWait(null)).toBe(false);
  });

  it('names each refusal', () => {
    expect(resendRefusal(failure('CONFLICT', [{ field: 'status', code: 'ALREADY_RESENT' }]))).toBe('already_resent');
    expect(resendRefusal(failure('CONFLICT', [{ field: 'status', code: 'NOT_RESENDABLE' }]))).toBe('not_resendable');
    expect(resendRefusal(failure('NOT_FOUND'))).toBe('not_found');
    expect(resendRefusal(failure('INTERNAL'))).toBeNull();
    expect(suppressionRefusal(failure('NOT_FOUND'), 'mark')).toBe('member_not_found');
    expect(suppressionRefusal(failure('NOT_FOUND'), 'clear')).toBe('suppression_not_found');
  });

  it('groups the open suppressions per member, HR first', () => {
    const items: EmailSuppression[] = [
      { membership_id: 'm1', employee: null, reason: 'PERMANENT_REFUSAL', created_at: '2026-12-26T09:00:00Z' },
      { membership_id: 'm2', employee: null, reason: 'HR_MARKED', created_at: '2026-12-25T09:00:00Z' },
      { membership_id: 'm1', employee: null, reason: 'HR_MARKED', created_at: '2026-12-26T10:00:00Z' },
    ];
    expect(suppressedMembers(items)).toEqual([
      { membershipId: 'm1', employee: null, reasons: ['HR_MARKED', 'PERMANENT_REFUSAL'], since: '2026-12-26T10:00:00Z' },
      { membershipId: 'm2', employee: null, reasons: ['HR_MARKED'], since: '2026-12-25T09:00:00Z' },
    ]);
  });

  it('builds the query from the filters and refuses a start after the end', () => {
    expect(toLogQuery(NO_LOG_FILTERS, 50)).toEqual({ limit: 50 });
    expect(toLogQuery({ status: 'FAILED', purpose: 'NOTICE', from: '2026-12-01', to: '2026-12-26' }, 50, 'c1')).toEqual({
      limit: 50,
      status: 'FAILED',
      purpose: 'NOTICE',
      from: '2026-12-01',
      to: '2026-12-26',
      cursor: 'c1',
    });
    expect(validateLogFilters({ ...NO_LOG_FILTERS, from: '2026-12-26', to: '2026-12-01' })).toEqual({ to: 'after_to' });
    expect(validateLogFilters({ ...NO_LOG_FILTERS, from: '2026-12-26', to: '2026-12-26' })).toEqual({});
  });
});

describe('mail log page (S4)', () => {
  it('is denied without alerts.email.manage and asks nothing', async () => {
    const { client, seen } = mockApi(configuredEmailDb(demoEmailLog()));
    renderScreen(<EmailLogPage />, { client, permissions: grantedPermissions(['platform.settings.read']) });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(seen.some((line) => line.includes('/v1/alerts/email'))).toBe(false);
  });

  it('shows each mail with its state explained, the summary, and never an address', async () => {
    const { client } = mockApi(configuredEmailDb(demoEmailLog()));
    const { container } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    expect(await screen.findByText('آخر 24 ساعة: 2 أُرسلت · 1 لم تُرسل · 1 ربما أُرسلت')).toBeInTheDocument();
    expect(screen.getByText('شخص واحد أوقف استلام البريد، فلا تصله بالبريد إلا الإشعارات الإلزامية.')).toBeInTheDocument();
    expect(screen.getByText('البريد موقوف عن شخص واحد، وتصله الإشعارات داخل النظام فقط.')).toBeInTheDocument();

    const refused = await mailOf('منى سالم', 'لم تُرسل');
    expect(within(refused).getByText(/رفض خادم المستلم هذا العنوان نهائياً/)).toBeInTheDocument();
    expect(within(refused).getByText('رمز رد الخادم: 550')).toBeInTheDocument();

    const unknown = await mailOf('خالد علي', 'ربما أُرسلت');
    expect(within(unknown).getByText(/انقطع الاتصال بعد إرسال الرسالة وقبل رد الخادم، فربما وصلت/)).toBeInTheDocument();
    expect(within(unknown).getByText(/لا يعيدها النظام تلقائياً حتى لا تصل مرتين/)).toBeInTheDocument();

    const retry = await mailOf('خالد علي', 'في الانتظار');
    expect(within(retry).getByText('رفض الخادم الرسالة مؤقتاً.')).toBeInTheDocument();
    expect(within(retry).getByText(/^ستُعاد المحاولة تلقائياً /)).toBeInTheDocument();
    expect(within(retry).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();

    const sent = await mailOf('سارة أحمد', 'إشعار');
    expect(within(sent).getByText(/طلب موافقة جديد \(3\) · خطاب جاهز \(1\)/)).toBeInTheDocument();
    expect(within(sent).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();
    // A test mail is never sent again.
    const test = await mailOf('سارة أحمد', 'رسالة تجربة');
    expect(within(test).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();

    const skipped = await mailOf('عضو بلا ملف موظف', 'أُلغي إرسالها');
    expect(within(skipped).getByText('المستلم لم يعد عضواً نشطاً في الشركة.')).toBeInTheDocument();
    expect(container.textContent).not.toMatch(/@/);
  });

  it('sends a failed mail again once: a new row, the button gone from the first one', async () => {
    const { client, db } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    const refused = await mailOf('منى سالم', 'لم تُرسل');
    await user.click(within(refused).getByRole('button', { name: /^إعادة الإرسال/ }));
    const dialog = await screen.findByRole('dialog', { name: 'إعادة إرسال الرسالة؟' });
    expect(within(dialog).getByText('تُرسل رسالة جديدة بالمحتوى نفسه إلى منى سالم.')).toBeInTheDocument();
    expect(within(dialog).queryByText(/فقد تصل مرتين/)).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'إعادة الإرسال' }));
    expect(await screen.findByText('أُضيفت الرسالة إلى قائمة الإرسال، وتظهر في أعلى السجل.')).toBeInTheDocument();
    const original = db.log.find((row) => row.status === 'FAILED')!;
    expect(db.log[0]).toMatchObject({ status: 'QUEUED', resent_from: original.id, recipient: { membership_id: MOCK_MEMBER_IDS.mona } });
    const again = await mailOf('منى سالم', 'لم تُرسل');
    expect(within(again).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();
    expect(await screen.findByText('إعادة إرسال لرسالة سابقة')).toBeInTheDocument();
  });

  it('warns that a mail that may have been sent can arrive twice', async () => {
    const { client } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR, locale: 'en' });
    await screen.findByRole('heading', { level: 2, name: 'Messages' });
    const row = (await screen.findAllByRole('listitem')).find((one) => within(one).queryByText('May have been sent'))!;
    await user.click(within(row).getByRole('button', { name: /^Send again/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Send this message again?' });
    expect(within(dialog).getByText('The first message may have arrived. If you send it again, the person may get it twice. Check first that it did not arrive.')).toBeInTheDocument();
    // Read first: the warning is part of the dialog's description.
    expect(dialog).toHaveAccessibleDescription(/Check first that it did not arrive\./);
  });

  it('says so when the mail was sent again already (409 ALREADY_RESENT) and reads the log again', async () => {
    const { client, seen } = mockApi(configuredEmailDb(demoEmailLog()), [
      http.post('*/v1/alerts/email/log/:id/resend', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'status', code: 'ALREADY_RESENT' }] } }, { status: 409 }),
      ),
    ]);
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    const refused = await mailOf('منى سالم', 'لم تُرسل');
    await user.click(within(refused).getByRole('button', { name: /^إعادة الإرسال/ }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'إعادة الإرسال' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('أُعيد إرسال هذه الرسالة من قبل. تُعاد كل رسالة مرة واحدة فقط.');
    expect(within(dialog).queryByRole('button', { name: 'إعادة الإرسال' })).toBeNull();
    const reads = seen.filter((line) => line.startsWith('GET /v1/alerts/email/log')).length;
    await user.click(within(dialog).getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(seen.filter((line) => line.startsWith('GET /v1/alerts/email/log')).length).toBe(reads + 1));
  });

  it('stops all mail to a member (HR_MARKED) from his mail, then resumes it', async () => {
    const { client, db, seen } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    const sent = await mailOf('سارة أحمد', 'إشعار');
    await user.click(within(sent).getByRole('button', { name: /^إيقاف البريد لهذا الشخص/ }));
    const dialog = await screen.findByRole('dialog', { name: 'إيقاف البريد إلى سارة أحمد؟' });
    expect(within(dialog).getByText(/لن تُرسل أي رسالة بريد إلى هذا الشخص مهما كان عنوانه/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'إيقاف البريد' }));
    expect(await screen.findByText('أُوقف البريد لهذا الشخص. تصله الإشعارات داخل النظام فقط.')).toBeInTheDocument();
    expect(db.suppressions[0]).toMatchObject({ membership_id: MOCK_MEMBER_IDS.sara, reason: 'HR_MARKED' });
    const stopped = screen.getByRole('region', { name: 'أشخاص لا يصلهم البريد' });
    expect(within(stopped).getByText('أوقفته الموارد البشرية')).toBeInTheDocument();
    // No second "stop" on her mails.
    expect(within(await mailOf('سارة أحمد', 'إشعار')).queryByRole('button', { name: /^إيقاف البريد/ })).toBeNull();

    const card = within(stopped).getByRole('heading', { level: 3, name: 'سارة أحمد' }).closest('li')!;
    await user.click(within(card).getByRole('button', { name: /^استئناف البريد/ }));
    const clear = await screen.findByRole('dialog', { name: 'استئناف البريد إلى سارة أحمد؟' });
    expect(within(clear).queryByText(/رفض خادم المستلم عنوانه من قبل/)).toBeNull();
    await user.click(within(clear).getByRole('button', { name: 'استئناف البريد' }));
    expect(await screen.findByText('استُؤنف البريد لهذا الشخص.')).toBeInTheDocument();
    expect(seen).toContain(`DELETE /v1/alerts/email/suppressions/${MOCK_MEMBER_IDS.sara}`);
    expect(db.suppressions.some((one) => one.membership_id === MOCK_MEMBER_IDS.sara)).toBe(false);
  });

  it('explains that a permanent refusal holds for the refused address only and warns before clearing it', async () => {
    const { client, db } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    const stopped = await screen.findByRole('region', { name: 'أشخاص لا يصلهم البريد' });
    const card = (await within(stopped).findByRole('heading', { level: 3, name: 'منى سالم' })).closest('li')!;
    expect(within(card).getByText(/يخص العنوان المرفوض فقط: إذا تغيّر بريد تسجيل الدخول تصل الرسائل إلى العنوان الجديد/)).toBeInTheDocument();
    await user.click(within(card).getByRole('button', { name: /^استئناف البريد/ }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/تأكد أن عنوانه صحيح الآن/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'استئناف البريد' }));
    expect(await within(stopped).findByText('لا يوجد شخص موقوف عنه البريد.')).toBeInTheDocument();
    expect(db.suppressions).toEqual([]);
  });

  it('shows the paused company with a link to the e-mail settings', async () => {
    const { client } = mockApi(configuredEmailDb({ ...demoEmailLog(), smtp: { ...MOCK_SMTP, transport_state: 'AUTH_FAILED' } }));
    renderScreen(<EmailLogPage />, { client, permissions: HR });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('إرسال البريد متوقف');
    expect(alert).toHaveTextContent(/لن تخرج أي رسالة حتى تصحّح بيانات الدخول وتحفظ إعدادات البريد/);
    expect(within(alert).getByRole('link', { name: 'فتح إعدادات البريد' })).toHaveAttribute('href', '/admin/email');
    // A mail sent again now would fail at once: the button waits for the fix.
    const refused = await mailOf('منى سالم', 'لم تُرسل');
    expect(within(refused).getByText('أصلح حالة الإرسال الظاهرة أعلى الصفحة أولاً، ثم أعد الإرسال.')).toBeInTheDocument();
    expect(within(refused).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();
  });

  it('holds "send again" while company e-mail is off', async () => {
    const { client } = mockApi(configuredEmailDb({ ...demoEmailLog(), enabled: false }));
    renderScreen(<EmailLogPage />, { client, permissions: HR });
    expect(await screen.findByText('إرسال الإشعارات بالبريد غير مفعّل')).toBeInTheDocument();
    const refused = await mailOf('منى سالم', 'لم تُرسل');
    expect(within(refused).getByText('أصلح حالة الإرسال الظاهرة أعلى الصفحة أولاً، ثم أعد الإرسال.')).toBeInTheDocument();
    expect(within(refused).queryByRole('button', { name: /^إعادة الإرسال/ })).toBeNull();
  });

  it('filters by status and day, and checks the days before asking', async () => {
    const { client, seen } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    await mailOf('منى سالم', 'لم تُرسل');
    await user.selectOptions(screen.getByLabelText('الحالة'), 'FAILED');
    await user.click(screen.getByRole('button', { name: 'عرض' }));
    await waitFor(() => expect(seen).toContain('GET /v1/alerts/email/log?limit=50&status=FAILED'));
    await waitFor(() => expect(screen.getAllByRole('listitem').filter((one) => within(one).queryByText('ربما أُرسلت'))).toHaveLength(0));

    const reads = seen.length;
    await user.type(screen.getByLabelText('من تاريخ'), '2026-12-26');
    await user.type(screen.getByLabelText('إلى تاريخ'), '2026-12-01');
    await user.click(screen.getByRole('button', { name: 'عرض' }));
    expect(await screen.findByText('تاريخ البداية بعد تاريخ النهاية.')).toBeInTheDocument();
    expect(seen.slice(reads).some((line) => line.startsWith('GET /v1/alerts/email/log'))).toBe(false);
  });

  it('opens on the status named in the URL: the E10 notice links to the failed mails (T-0173)', async () => {
    expect(logFiltersFromSearch('?status=FAILED')).toEqual({ ...NO_LOG_FILTERS, status: 'FAILED' });
    // Anything that is not a status of the contract is dropped, never sent to the server.
    expect(logFiltersFromSearch('?status=failed')).toEqual(NO_LOG_FILTERS);
    expect(logFiltersFromSearch('?status=<b>')).toEqual(NO_LOG_FILTERS);
    expect(logFiltersFromSearch('')).toEqual(NO_LOG_FILTERS);

    window.history.replaceState(null, '', '/admin/email/log?status=FAILED');
    try {
      const { client, seen } = mockApi(configuredEmailDb(demoEmailLog()));
      renderScreen(<EmailLogPage />, { client, permissions: HR });
      await mailOf('منى سالم', 'لم تُرسل');
      expect(screen.getByLabelText('الحالة')).toHaveValue('FAILED');
      expect(seen.filter((line) => line.startsWith('GET /v1/alerts/email/log?'))).toEqual(['GET /v1/alerts/email/log?limit=50&status=FAILED']);
    } finally {
      window.history.replaceState(null, '', '/');
    }
  });

  it('says when no mail matches, and when there is none yet', async () => {
    const { client } = mockApi(configuredEmailDb(demoEmailLog()));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR, locale: 'en' });
    await screen.findByRole('heading', { level: 2, name: 'Messages' });
    await user.selectOptions(screen.getByLabelText('Status'), 'SENDING');
    await user.click(screen.getByRole('button', { name: 'Show' }));
    expect(await screen.findByText('No messages match this filter.')).toBeInTheDocument();

    const empty = mockApi(configuredEmailDb());
    renderScreen(<EmailLogPage />, { client: empty.client, permissions: HR, locale: 'en' });
    expect(await screen.findByText('No messages yet. Every e-mail the system sends shows here.')).toBeInTheDocument();
  });

  it('pages with the cursor', async () => {
    const log = Array.from({ length: 55 }, (_, index) =>
      mockMail({ status: 'SENT', created_at: new Date(Date.now() - (index + 1) * 60_000).toISOString() }),
    );
    const { client, seen } = mockApi(configuredEmailDb({ log }));
    const { user } = renderScreen(<EmailLogPage />, { client, permissions: HR });
    await waitFor(() => expect(screen.getAllByRole('listitem')).toHaveLength(50));
    await user.click(screen.getByRole('button', { name: 'عرض المزيد' }));
    await waitFor(() => expect(screen.getAllByRole('listitem')).toHaveLength(55));
    expect(seen).toContain('GET /v1/alerts/email/log?limit=50&cursor=50');
    expect(screen.getByText('لا توجد رسائل أخرى.')).toBeInTheDocument();
  });

  it('shows the load error with a retry', async () => {
    const { client } = mockApi(configuredEmailDb(), [
      http.get('*/v1/alerts/email/log', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 })),
    ]);
    renderScreen(<EmailLogPage />, { client, permissions: HR });
    expect(await screen.findByRole('button', { name: /إعادة المحاولة/ })).toBeInTheDocument();
  });
});
