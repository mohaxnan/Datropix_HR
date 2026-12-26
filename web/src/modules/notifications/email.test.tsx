import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { MOCK_SMTP, type EmailDb, configuredEmailDb, createEmailDb, createEmailHandlers } from '@/mocks/emailHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { EMAIL_MANAGE, type EmailSettings, type MyEmailPreferences } from './emailApi';
import { EmailSettingsPage } from './EmailSettingsPage';
import {
  draftFromSettings,
  emailDraftDirty,
  emailServerErrors,
  endpointChanged,
  myEmailRefusal,
  myKinds,
  parseEmailDraft,
  passwordState,
  toMyUpdate,
} from './emailModel';
import { MyEmailPage } from './MyEmailPage';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([EMAIL_MANAGE]);
const MARKER_PASSWORD = 'marker-pass-7731';

function mockApi(db: EmailDb, extra: RequestHandler[] = []) {
  const seen: string[] = [];
  const spy = http.all('*', ({ request }) => {
    seen.push(`${request.method} ${new URL(request.url).pathname}`);
  });
  return { client: createMockApiClient([spy, ...extra, ...createEmailHandlers(db)]), db, seen };
}

function refusal(status: number, code: string, details: Array<{ field: string; code: string }>) {
  return HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });
}

function settingsOf(db: EmailDb): EmailSettings {
  return {
    enabled: db.enabled,
    transport: 'COMPANY',
    smtp: db.smtp,
    kinds: [
      { kind: 'APPROVAL_WAITING', enabled: true, mandatory: true },
      { kind: 'LETTER_READY', enabled: false, mandatory: false },
    ],
    digest_hour: 7,
    weekly_day: 0,
    platform_sender_available: false,
  };
}

describe('email settings model', () => {
  const settings = settingsOf(configuredEmailDb());

  it('asks for the password again only when host, port, security or user name change', () => {
    const draft = draftFromSettings(settings);
    expect(passwordState(draft.server, settings.smtp)).toBe('keep');
    expect(endpointChanged({ ...draft.server, host: ' SMTP.example.com ' }, settings.smtp)).toBe(false);
    for (const change of [{ host: 'mail.example.org' }, { port: '465' }, { security: 'TLS' as const }, { username: 'other@example.com' }]) {
      expect(passwordState({ ...draft.server, ...change }, settings.smtp), JSON.stringify(change)).toBe('again');
    }
    // Sender name or reply-to changes keep the password.
    expect(passwordState({ ...draft.server, from_name_en: 'HR', reply_to: 'hr@example.com' }, settings.smtp)).toBe('keep');
    expect(passwordState({ ...draft.server, username: '' }, settings.smtp)).toBe('dropped');
    expect(passwordState(draft.server, null)).toBe('none');
  });

  it('validates like the server and never sends an empty password (absent = keep)', () => {
    const draft = draftFromSettings(settings);
    const kept = parseEmailDraft(draft, settings);
    expect(kept.ok).toBe(true);
    expect(kept.ok && kept.body.smtp && 'password' in kept.body.smtp).toBe(false);
    expect(kept.ok && kept.body.transport).toBe('COMPANY');
    expect(kept.ok && kept.body.kinds).toEqual([
      { kind: 'APPROVAL_WAITING', enabled: true },
      { kind: 'LETTER_READY', enabled: false },
    ]);
    const moved = parseEmailDraft({ ...draft, server: { ...draft.server, host: 'mail.example.org' } }, settings);
    expect(moved.ok ? null : moved.errors).toEqual({ password: 'password_required' });
    const bad = parseEmailDraft(
      { ...draft, server: { ...draft.server, host: '', from_address: 'not an address', username: '', password: 'x' } },
      settings,
    );
    expect(bad.ok ? null : bad.errors).toEqual({ host: 'host_required', from_address: 'from_address', username: 'username_required' });
    const none = parseEmailDraft({ ...draft, enabled: true, server: { ...draft.server, host: '', username: '', from_address: '', from_name_ar: '', from_name_en: '' } }, { ...settings, smtp: null });
    expect(none.ok ? null : none.errors).toEqual({ server: 'no_server' });
  });

  it('puts each server field code under its field', () => {
    expect(
      emailServerErrors([
        { field: 'smtp.host', code: 'FORBIDDEN_ADDRESS' },
        { field: 'smtp.password', code: 'REQUIRED' },
        { field: 'smtp.from_name_ar', code: 'INVALID' },
        { field: 'kinds[3].kind', code: 'UNKNOWN_KIND' },
        { field: 'transport', code: 'NOT_AVAILABLE' },
        { field: 'smtp', code: 'REQUIRED' },
        { field: 'weekly_day', code: 'OUT_OF_RANGE' },
      ]),
    ).toEqual({
      host: 'host_forbidden',
      password: 'password_required',
      from_name_ar: 'from_name',
      kinds: 'unknown_kind',
      transport: 'platform_unavailable',
      server: 'no_server',
      weekly_day: 'weekly_day',
    });
    expect(emailServerErrors([{ field: 'smtp.host', code: 'UNRESOLVABLE' }])).toEqual({ host: 'host_unresolvable' });
    expect(emailServerErrors([{ field: 'other', code: 'X' }])).toBeNull();
  });

  it('a typed password makes the form dirty (the test uses saved settings only)', () => {
    const draft = draftFromSettings(settings);
    expect(emailDraftDirty({ ...draft, replacePassword: true }, settings)).toBe(false);
    expect(emailDraftDirty({ ...draft, server: { ...draft.server, password: 'x' } }, settings)).toBe(true);
  });
});

describe('my email choices model', () => {
  const prefs: MyEmailPreferences = {
    language: null,
    mode: 'INSTANT',
    muted_kinds: ['TASK_OVERDUE'],
    kinds: [
      { kind: 'APPROVAL_WAITING', mandatory: true, company_enabled: true },
      { kind: 'APPROVAL_REMINDER', mandatory: true, company_enabled: false },
      { kind: 'LETTER_READY', mandatory: false, company_enabled: true },
      { kind: 'TASK_OVERDUE', mandatory: false, company_enabled: false },
    ],
  };

  it('locks the mandatory kinds and lists only what the company sends', () => {
    expect(myKinds(prefs)).toEqual({ locked: ['APPROVAL_WAITING'], optional: ['LETTER_READY'], inAppOnly: 2 });
  });

  it('never sends a mandatory kind as muted and keeps hidden choices', () => {
    expect(toMyUpdate({ language: 'EN', mode: 'OFF', muted: ['LETTER_READY', 'APPROVAL_WAITING', 'TASK_OVERDUE'] }, prefs)).toEqual({
      language: 'EN',
      mode: 'OFF',
      muted_kinds: ['LETTER_READY', 'TASK_OVERDUE'],
    });
  });

  it('names the kind of a MANDATORY_KIND refusal', () => {
    expect(myEmailRefusal([{ field: 'muted_kinds[1]', code: 'MANDATORY_KIND' }], ['LETTER_READY', 'APPROVAL_WAITING'])).toEqual({
      key: 'mandatory_kind',
      kind: 'APPROVAL_WAITING',
    });
    expect(myEmailRefusal([{ field: 'muted_kinds[0]', code: 'DUPLICATE' }], ['X'])).toEqual({ key: 'muted_unknown', kind: 'X' });
    expect(myEmailRefusal([], [])).toBeNull();
  });
});

describe('company email settings page (S4)', () => {
  it('is denied without alerts.email.manage and asks nothing', async () => {
    const { client, seen } = mockApi(configuredEmailDb());
    renderScreen(<EmailSettingsPage />, { client, permissions: grantedPermissions(['platform.settings.read']) });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(seen.some((line) => line.includes('/v1/alerts/email'))).toBe(false);
  });

  it('shows a saved password as «محفوظة», never its value, and the state with text', async () => {
    const { client } = mockApi(configuredEmailDb({ password: MARKER_PASSWORD }));
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    expect(await screen.findByText('محفوظة')).toBeInTheDocument();
    expect(screen.getByText('يعمل')).toBeInTheDocument();
    expect(screen.getByText(/^· آخر تجربة ناجحة:/)).toBeInTheDocument();
    expect(screen.getByLabelText(/^عنوان الخادم/)).toHaveValue('smtp.example.com');
    expect(screen.getByLabelText(/^عنوان الخادم/)).toHaveAttribute('dir', 'ltr');
    expect(screen.queryByDisplayValue(MARKER_PASSWORD)).toBeNull();
    expect(screen.queryByLabelText(/^كلمة المرور/)).toBeNull();
    // The platform sender does not exist: no choice about it.
    expect(screen.queryByText(/المنصة/)).toBeNull();
    // Changing the password opens an empty box that keeps the saved one when left empty.
    await user.click(screen.getByRole('button', { name: 'تغيير كلمة المرور' }));
    const box = screen.getByLabelText(/^كلمة المرور/);
    expect(box).toHaveValue('');
    expect(box).toHaveAttribute('type', 'password');
    expect(box).toHaveAttribute('autocomplete', 'new-password');
    expect(box).toHaveAccessibleDescription(/اتركها فارغة للإبقاء على كلمة المرور المحفوظة/);
  });

  it('says BEFORE saving that a changed server needs the password again, then saves it', async () => {
    const { client, db, seen } = mockApi(configuredEmailDb());
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    const host = await screen.findByLabelText(/^عنوان الخادم/);
    await user.clear(host);
    await user.type(host, 'mail.example.org');
    expect(screen.getByText(/فأدخل كلمة المرور من جديد قبل الحفظ/)).toBeInTheDocument();
    const box = screen.getByLabelText(/^كلمة المرور/);
    expect(box).toHaveAttribute('aria-required', 'true');
    // The test mail uses the saved server: the button gives way to a hint while the form has changes.
    expect(screen.queryByRole('button', { name: 'أرسل لي رسالة تجربة' })).toBeNull();
    expect(screen.getByText('احفظ التغييرات أولاً؛ رسالة التجربة تستخدم الإعدادات المحفوظة.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText(/أدخل كلمة المرور من جديد: تغيّرت بيانات الاتصال/)).toBeInTheDocument();
    expect(seen.filter((line) => line === 'PUT /v1/alerts/email/settings')).toHaveLength(0);

    await user.type(box, MARKER_PASSWORD);
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('تم الحفظ. تغيّر الخادم، فأرسل رسالة تجربة للتأكد.')).toBeInTheDocument();
    expect(db.password).toBe(MARKER_PASSWORD);
    expect(db.smtp).toMatchObject({ host: 'mail.example.org', transport_state: 'UNTESTED', verified_at: null, password_set: true });
    expect(screen.getByText('لم يُجرَّب بعد')).toBeInTheDocument();
    expect(screen.getByText('محفوظة')).toBeInTheDocument();
    expect(screen.queryByDisplayValue(MARKER_PASSWORD)).toBeNull();
  });

  it('keeps the password when only the sender name changes', async () => {
    const { client, db } = mockApi(configuredEmailDb({ password: MARKER_PASSWORD }));
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    const name = await screen.findByLabelText('اسم المُرسِل بالإنجليزية');
    await user.clear(name);
    await user.type(name, 'People team');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('تم الحفظ. تغيّر الخادم، فأرسل رسالة تجربة للتأكد.')).toBeInTheDocument();
    expect(db.password).toBe(MARKER_PASSWORD);
    const body = db.received.at(-1) as { smtp: Record<string, unknown> };
    expect('password' in body.smtp).toBe(false);
  });

  it('shows the 400 field codes under their fields (E9 refusal)', async () => {
    const { client } = mockApi(createEmailDb());
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    expect(await screen.findByText('لم يُضبط خادم بريد بعد. أدخل بيانات خادم بريد شركتك لتبدأ.')).toBeInTheDocument();
    await user.type(screen.getByLabelText(/^عنوان الخادم/), '10.0.0.5');
    await user.type(screen.getByLabelText(/^عنوان المُرسِل/), 'hr@example.com');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    const message = await screen.findByText(/لا يُسمح بهذا العنوان لأنه يشير إلى شبكة داخلية أو خاصة/);
    expect(screen.getByLabelText(/^عنوان الخادم/)).toHaveAccessibleDescription(expect.stringContaining(message.textContent!));
    expect(screen.getByLabelText(/^عنوان الخادم/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('opens the password box when the server still answers smtp.password REQUIRED', async () => {
    const { client } = mockApi(configuredEmailDb(), [
      http.put('*/v1/alerts/email/settings', () => refusal(400, 'VALIDATION_FAILED', [{ field: 'smtp.password', code: 'REQUIRED' }])),
    ]);
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Save settings' }));
    expect(await screen.findByText(/Enter the password again: the connection details changed/)).toBeInTheDocument();
    expect(screen.getByLabelText(/^Password/)).toBeInTheDocument();
  });

  it('refuses to turn sending on without a server', async () => {
    const { client, seen } = mockApi(createEmailDb());
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    await user.click(await screen.findByRole('switch', { name: 'إرسال الإشعارات بالبريد' }));
    expect(screen.getByText('لم تنجح رسالة تجربة بعد. ننصح بإرسال رسالة تجربة قبل التفعيل.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('أدخل بيانات خادم البريد قبل تفعيل الإرسال.')).toBeInTheDocument();
    expect(seen.filter((line) => line === 'PUT /v1/alerts/email/settings')).toHaveLength(0);
  });

  it('switches kinds and digest time; mandatory kinds are marked', async () => {
    const { client, db } = mockApi(configuredEmailDb());
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    const approvals = await screen.findByRole('checkbox', { name: 'طلب موافقة جديد' });
    expect(approvals).toHaveAccessibleDescription(/لا يستطيع المعتمِد إيقافها من اختياراته/);
    expect(screen.getAllByText('إلزامي للمستلم')).toHaveLength(2);
    await user.click(screen.getByRole('checkbox', { name: 'قرب انتهاء مستند' }));
    await user.selectOptions(screen.getByLabelText('ساعة الملخص (بتوقيت السعودية)'), '9');
    await user.selectOptions(screen.getByLabelText('يوم الملخص الأسبوعي'), '4');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('تم حفظ إعدادات البريد.')).toBeInTheDocument();
    expect(db.kinds).not.toContain('DOCUMENT_EXPIRING');
    expect(db.kinds).toContain('APPROVAL_WAITING');
    expect(db.digestHour).toBe(9);
    expect(db.weeklyDay).toBe(4);
    // Nothing about the server changed: the result stays as tested.
    expect(db.smtp?.transport_state).toBe('OK');
  });

  it('sends a test (202) and shows the transport state once read again', async () => {
    const { client, db } = mockApi(configuredEmailDb({ smtp: { ...MOCK_SMTP, transport_state: 'UNTESTED', verified_at: null } }));
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'أرسل لي رسالة تجربة' }));
    expect(await screen.findByText(/طُلبت رسالة التجربة، وستصل إلى البريد الذي تسجّل الدخول به/)).toBeInTheDocument();
    expect(db.tests).toBe(1);
    await user.click(screen.getByRole('button', { name: 'تحديث الحالة' }));
    expect(await screen.findByText(/وصلت رسالة التجربة إلى خادم البريد/)).toBeInTheDocument();
    expect(screen.getByText('يعمل')).toBeInTheDocument();
  });

  it('shows a failed test with its reason and the help', async () => {
    const { client } = mockApi(configuredEmailDb({ testResult: 'AUTH_FAILED' }));
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Send me a test message' }));
    await user.click(await screen.findByRole('button', { name: 'Refresh status' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The test message was not sent: The server refused the sign-in — sending is paused');
    expect(screen.getByText('Correct the user name or password and save; sending resumes after you save.')).toBeInTheDocument();
  });

  it('shows the 429 after 5 tests an hour', async () => {
    const { client } = mockApi(configuredEmailDb({ tests: 5 }));
    const { user } = renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'أرسل لي رسالة تجربة' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('أُرسلت 5 رسائل تجربة خلال الساعة الأخيرة، وهو الحد. حاول بعد قليل.');
  });

  it('offers no test before a server is saved', async () => {
    const { client } = mockApi(createEmailDb());
    renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    expect(await screen.findByText('احفظ بيانات خادم البريد أولاً، ثم أرسل رسالة تجربة.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'أرسل لي رسالة تجربة' })).toBeNull();
  });

  it('shows the load error with a retry', async () => {
    const { client } = mockApi(configuredEmailDb(), [http.get('*/v1/alerts/email/settings', () => refusal(500, 'INTERNAL', []))]);
    renderScreen(<EmailSettingsPage />, { client, permissions: HR });
    expect(await screen.findByRole('button', { name: /إعادة المحاولة/ })).toBeInTheDocument();
  });
});

describe('my email choices page (S5)', () => {
  it('shows the approval kinds on and locked with the reason, and saves the rest', async () => {
    const { client, db } = mockApi(configuredEmailDb());
    const { user } = renderScreen(<MyEmailPage />, { client, permissions: grantedPermissions([]) });
    expect(await screen.findByRole('heading', { level: 1, name: 'إشعارات البريد' })).toBeInTheDocument();
    const locked = screen.getByText('طلب موافقة جديد').closest('li')!;
    expect(within(locked).getByText('إلزامي: تجعله شركتك يصل بالبريد حتى لا يتأخر أي قرار.')).toBeInTheDocument();
    expect(within(locked).queryByRole('checkbox')).toBeNull();
    expect(within(locked).queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('switch', { name: 'تذكير بطلب موافقة' })).toBeNull();
    expect(screen.getByRole('radio', { name: /^فوراً/ })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'لغة الشركة' })).toBeChecked();
    // Digests are not sent yet: DAILY and WEEKLY say so, INSTANT and OFF do not.
    expect(screen.getAllByText('تبدأ رسائل الملخص بالوصول قريباً.')).toHaveLength(2);
    expect(screen.getByRole('radio', { name: /^ملخص يومي/ })).toHaveAccessibleDescription('تبدأ رسائل الملخص بالوصول قريباً.');
    expect(screen.getByRole('radio', { name: /^ملخص أسبوعي/ })).toHaveAccessibleDescription('تبدأ رسائل الملخص بالوصول قريباً.');
    expect(screen.getByRole('radio', { name: /^فوراً/ })).not.toHaveAccessibleDescription();

    await user.click(screen.getByRole('switch', { name: 'قرب انتهاء مستند' }));
    await user.click(screen.getByRole('radio', { name: /^ملخص يومي/ }));
    await user.click(screen.getByRole('radio', { name: 'English' }));
    await user.click(screen.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('تم حفظ اختيارات البريد.')).toBeInTheDocument();
    expect(db.mine).toEqual({ language: 'EN', mode: 'DAILY', muted: ['DOCUMENT_EXPIRING'] });
    expect(screen.getByRole('switch', { name: 'قرب انتهاء مستند' })).not.toBeChecked();
  });

  it('lists only the kinds the company sends and counts the others', async () => {
    const { client } = mockApi(configuredEmailDb({ kinds: ['APPROVAL_WAITING', 'LETTER_READY'] }));
    renderScreen(<MyEmailPage />, { client, permissions: grantedPermissions([]) });
    expect(await screen.findByRole('switch', { name: 'خطاب جاهز' })).toBeChecked();
    expect(screen.queryByRole('switch', { name: 'قسيمة راتب جديدة' })).toBeNull();
    expect(screen.getByText('7 أنواع أخرى تصل داخل النظام فقط.')).toBeInTheDocument();
  });

  it('says so when the company sends nothing by e-mail', async () => {
    const { client } = mockApi(createEmailDb({ kinds: [] }));
    renderScreen(<MyEmailPage />, { client, permissions: grantedPermissions([]), locale: 'en' });
    expect(await screen.findByText('Your company does not send notifications by e-mail now, so you get them in the app only.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
  });

  it('shows a MANDATORY_KIND refusal with the kind', async () => {
    const { client } = mockApi(configuredEmailDb({ mine: { language: null, mode: 'INSTANT', muted: [] } }), [
      http.put('*/v1/me/email-preferences', () => refusal(400, 'VALIDATION_FAILED', [{ field: 'muted_kinds[0]', code: 'MANDATORY_KIND' }])),
    ]);
    const { user } = renderScreen(<MyEmailPage />, { client, permissions: grantedPermissions([]) });
    await user.click(await screen.findByRole('switch', { name: 'خطاب جاهز' }));
    await user.click(screen.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('لا يمكن إيقاف «خطاب جاهز»: تجعله شركتك إلزامياً حتى لا يتأخر أي قرار.');
  });

  it('the mock refuses to mute a mandatory kind, like the server', async () => {
    const { client } = mockApi(configuredEmailDb());
    const result = await client.PUT('/v1/me/email-preferences', { body: { mode: 'INSTANT', muted_kinds: ['APPROVAL_WAITING'] } });
    expect(result.response.status).toBe(400);
    await waitFor(() => expect(result.error).toMatchObject({ error: { details: [{ field: 'muted_kinds[0]', code: 'MANDATORY_KIND' }] } }));
  });
});
