import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LettersDb, codeOf, createLettersDb, createLettersHandlers, issueLetter } from '@/mocks/lettersHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LetterTemplatesPage } from './LetterTemplatesPage';
import { LettersPage, MyLettersPage } from './LettersPages';
import { VerifyLetterPage } from './VerifyLetterPage';

vi.setConfig({ testTimeout: 20_000 });

const ALL = grantedPermissions([
  PERMISSION.lettersRead,
  PERMISSION.lettersRequest,
  PERMISSION.lettersRequestOnBehalf,
  PERMISSION.lettersRevoke,
  PERMISSION.lettersTemplateRead,
  PERMISSION.lettersTemplateManage,
]);

function mockApi(extra: RequestHandler[] = [], { linked = true }: { linked?: boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db: LettersDb = createLettersDb({ people });
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: linked ? db.meEmployeeId : null }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createLettersHandlers(db)]);
  return { client, db, people };
}

function spyDownloads() {
  const saved: Blob[] = [];
  vi.spyOn(URL, 'createObjectURL').mockImplementation((blob) => {
    saved.push(blob as Blob);
    return 'blob:letter';
  });
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
  const clicks = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
  return { saved, clicks };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('My letters', () => {
  it('lists my issued letter and downloads its PDF', async () => {
    const { client, db } = mockApi();
    const { saved, clicks } = spyDownloads();
    const { user } = renderScreen(<MyLettersPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'خطاباتي' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'خطاباتي' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + 1);
    expect(within(rows[1]!).getByText('تعريف بالراتب')).toBeInTheDocument();
    expect(within(rows[1]!).getByText('صادر')).toBeInTheDocument();

    const mine = db.letters[0]!;
    await user.click(within(rows[1]!).getByRole('button', { name: `تنزيل PDF ${mine.reference}` }));
    await waitFor(() => expect(clicks).toHaveBeenCalledTimes(1));
    expect(saved[0]!.size).toBeGreaterThan(0);
    const anchor = clicks.mock.contexts[0] as HTMLAnchorElement;
    expect(anchor.download).toBe(`${mine.reference}.pdf`);
  });

  it('requests an embassy letter: the country is required, then it is pending', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLettersPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request a letter' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request a letter' });
    expect(within(dialog).queryByLabelText(/^Employee/)).toBeNull();
    expect(within(dialog).queryByLabelText(/Embassy the letter/)).toBeNull();
    await user.selectOptions(within(dialog).getByLabelText(/^Letter type/), 'EMBASSY');
    await user.selectOptions(within(dialog).getByLabelText(/^Letter language/), 'EN');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(within(dialog).getByText('This field is required.')).toBeInTheDocument();

    await user.type(within(dialog).getByLabelText(/Embassy the letter/), 'Embassy of Testland');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.letters).toHaveLength(4));
    expect(db.letters[3]).toMatchObject({
      employee_id: db.meEmployeeId,
      letter_type: 'EMBASSY',
      language: 'EN',
      addressee: 'Embassy of Testland',
      status: 'PENDING',
    });
    expect(await screen.findByText(`Letter request ${db.letters[3]!.reference} sent for approval.`)).toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'My letters' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 2);
    expect(within(table).getByRole('link', { name: 'Open the approval request' })).toHaveAttribute(
      'href',
      `/requests/${db.letters[3]!.approval_request_id}`,
    );
  });

  it('needs a purpose for a no-objection letter', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLettersPage />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'طلب خطاب' }));
    const dialog = await screen.findByRole('dialog', { name: 'طلب خطاب' });
    await user.selectOptions(within(dialog).getByLabelText(/^نوع الخطاب/), 'NOC');
    await user.click(within(dialog).getByRole('button', { name: 'أرسل الطلب' }));
    expect(within(dialog).getByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^الغرض من الخطاب/), 'عمل إضافي');
    await user.click(within(dialog).getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(db.letters).toHaveLength(4));
    expect(db.letters[3]).toMatchObject({ letter_type: 'NOC', language: 'AR', purpose: 'عمل إضافي', addressee: null });
  });

  it('explains an account without an employee record', async () => {
    const { client } = mockApi([], { linked: false });
    renderScreen(<MyLettersPage />, { client, permissions: ALL });
    expect(await screen.findByText(/حسابك غير مربوط بملف موظف/)).toBeInTheDocument();
  });

  it('shows the empty state with the request action', async () => {
    const { client, db } = mockApi();
    db.letters.splice(0, db.letters.length);
    renderScreen(<MyLettersPage />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد لديك خطابات')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'طلب خطاب' })).toHaveLength(2);
  });

  it('hides the request action without the permission', async () => {
    const { client } = mockApi();
    renderScreen(<MyLettersPage />, { client, permissions: grantedPermissions([PERMISSION.lettersRead]) });
    await screen.findByRole('table', { name: 'خطاباتي' });
    expect(screen.queryByRole('button', { name: 'طلب خطاب' })).toBeNull();
  });
});

describe('HR letters list', () => {
  it('lists every letter, filters by status and revokes an issued one', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<LettersPage />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'خطابات الموظفين' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 3);
    expect(await within(table).findByText(people.employees[1]!.full_name_ar)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'خطابات الموظفين' })).getAllByRole('row')).toHaveLength(1 + 1));
    await user.click(screen.getByRole('button', { name: 'الكل' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'خطابات الموظفين' })).getAllByRole('row')).toHaveLength(1 + 3));

    const noc = db.letters[2]!;
    await user.click(screen.getByRole('button', { name: `سحب الخطاب ${noc.reference}` }));
    const dialog = await screen.findByRole('dialog', { name: 'سحب الخطاب' });
    await user.click(within(dialog).getByRole('button', { name: 'اسحب الخطاب' }));
    expect(await screen.findByText(`سُحب الخطاب ${noc.reference}، ولم يعد صالحاً.`)).toBeInTheDocument();
    expect(noc.status).toBe('REVOKED');
    expect(screen.queryByRole('button', { name: `سحب الخطاب ${noc.reference}` })).toBeNull();
    expect(screen.queryByRole('button', { name: `تنزيل PDF ${noc.reference}` })).toBeNull();
    expect(within(screen.getByRole('table', { name: 'خطابات الموظفين' })).getByText('مسحوب')).toBeInTheDocument();
  });

  it('files a salary transfer letter for an employee', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<LettersPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Letter for an employee' }));
    const dialog = await screen.findByRole('dialog', { name: 'Letter for an employee' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(within(dialog).getByLabelText(/^Employee/), people.employees[4]!.id);
    await user.selectOptions(within(dialog).getByLabelText(/^Letter type/), 'SALARY_TRANSFER');
    await user.type(within(dialog).getByLabelText(/^Bank name/), 'Test Bank');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.letters).toHaveLength(4));
    expect(db.letters[3]).toMatchObject({ employee_id: people.employees[4]!.id, letter_type: 'SALARY_TRANSFER', addressee: 'Test Bank' });
  });

  it('shows a server refusal on the field (template switched off)', async () => {
    const { client, db } = mockApi();
    db.templates.find((item) => item.letter_type === 'EXPERIENCE' && item.language === 'AR')!.active = false;
    const { user } = renderScreen(<MyLettersPage />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'طلب خطاب' }));
    const dialog = await screen.findByRole('dialog', { name: 'طلب خطاب' });
    await user.selectOptions(within(dialog).getByLabelText(/^نوع الخطاب/), 'EXPERIENCE');
    await user.click(within(dialog).getByRole('button', { name: 'أرسل الطلب' }));
    expect(await within(dialog).findByText('هذا النوع من الخطابات موقوف حالياً في الشركة.')).toBeInTheDocument();
    expect(db.letters).toHaveLength(3);
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/letters', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<LettersPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});

describe('Letter templates', () => {
  it('lists 5 types × 2 languages and edits one with a placeholder', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LetterTemplatesPage />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'نماذج الخطابات' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 10);

    await user.click(screen.getByRole('button', { name: 'تعديل تعريف بالراتب — عربي' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل نموذج تعريف بالراتب — عربي' });
    const body = within(dialog).getByLabelText(/^نص الخطاب/);
    expect(body).toHaveAttribute('dir', 'rtl');
    await user.clear(body);
    await user.type(body, 'نص {{{{bad.key}} ');
    expect(within(dialog).getByText('حقول غير معروفة:')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(within(dialog).getByText(/في النص حقول غير معروفة: bad.key/)).toBeInTheDocument();

    await user.clear(body);
    await user.type(body, 'الراتب الإجمالي: ');
    await user.click(within(dialog).getByRole('button', { name: /salary\.total/ }));
    expect(body).toHaveValue('الراتب الإجمالي: {{salary.total}}');
    await user.click(within(dialog).getByRole('checkbox', { name: /مفعّل/ }));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ نموذج تعريف بالراتب — عربي.')).toBeInTheDocument();
    const saved = db.templates.find((item) => item.letter_type === 'SALARY_CERTIFICATE' && item.language === 'AR')!;
    expect(saved).toMatchObject({ body: 'الراتب الإجمالي: {{salary.total}}', active: false });
    // The Arabic row comes first (types × AR, EN).
    const row = within(screen.getByRole('table', { name: 'نماذج الخطابات' })).getAllByRole('rowheader', { name: 'تعريف بالراتب' })[0]!.closest('tr')!;
    expect(within(row).getByText('موقوف')).toBeInTheDocument();
  });

  it('offers no editing without the manage permission', async () => {
    const { client } = mockApi();
    renderScreen(<LetterTemplatesPage />, { client, permissions: grantedPermissions([PERMISSION.lettersTemplateRead]) });
    await screen.findByRole('table', { name: 'نماذج الخطابات' });
    expect(screen.queryByRole('button', { name: /^تعديل/ })).toBeNull();
  });
});

describe('Public verification', () => {
  it('shows a valid letter with its type and date only', async () => {
    const { client, db, people } = mockApi();
    const code = codeOf(db, db.letters[0]!.id)!;
    window.history.replaceState(null, '', `/verify/${code}`);
    renderScreen(<VerifyLetterPage />, { client });
    expect(await screen.findByRole('heading', { name: 'الخطاب صحيح' })).toBeInTheDocument();
    expect(screen.getByText('تعريف بالراتب')).toBeInTheDocument();
    expect(screen.queryByText(people.employees[0]!.full_name_ar)).toBeNull();
    expect(screen.getByLabelText(/^رمز التحقق/)).toHaveValue(code);
  });

  it('tells a revoked letter and an unknown code apart', async () => {
    const { client, db } = mockApi();
    const pending = db.letters[1]!;
    const code = issueLetter(db, pending.id)!;
    Object.assign(pending, { status: 'REVOKED' });
    window.history.replaceState(null, '', `/verify/${code.toLowerCase()}`);
    const view = renderScreen(<VerifyLetterPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'The letter was revoked' })).toBeInTheDocument();
    expect(screen.getByText('Embassy letter')).toBeInTheDocument();
    view.unmount();

    window.history.replaceState(null, '', '/verify/ZZZZ-ZZZZ-ZZZZ-ZZZZ');
    renderScreen(<VerifyLetterPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'No valid letter with this code' })).toBeInTheDocument();
    expect(screen.queryByText('Letter type')).toBeNull();
  });

  it('asks to wait a minute on 429', async () => {
    const { client, db } = mockApi();
    db.throttle = 1;
    window.history.replaceState(null, '', '/verify/ABCD');
    renderScreen(<VerifyLetterPage />, { client });
    expect(await screen.findByText(/حاول مرة أخرى بعد دقيقة/)).toBeInTheDocument();
  });

  it('checks a typed code from /verify', async () => {
    const { client, db } = mockApi();
    const code = codeOf(db, db.letters[2]!.id)!;
    window.history.replaceState(null, '', '/verify');
    const { user } = renderScreen(<VerifyLetterPage />, { client });
    await user.click(screen.getByRole('button', { name: 'تحقّق' }));
    expect(screen.getByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.type(screen.getByLabelText(/^رمز التحقق/), code.replace(/-/g, ' ').toLowerCase());
    await user.click(screen.getByRole('button', { name: 'تحقّق' }));
    expect(window.location.pathname).toBe(`/verify/${code}`);
    expect(await screen.findByRole('heading', { name: 'الخطاب صحيح' })).toBeInTheDocument();
    expect(screen.getByText('خطاب عدم ممانعة')).toBeInTheDocument();
  });

  it('opens from the app without a session request', async () => {
    const { db } = mockApi();
    const session = vi.fn(() => HttpResponse.json({}, { status: 401 }));
    const code = codeOf(db, db.letters[0]!.id)!;
    const client = createMockApiClient([http.get('*/v1/auth/session', session), ...createLettersHandlers(db)]);
    window.history.replaceState(null, '', `/verify/${code}`);
    renderScreen(<App />, { client });
    expect(await screen.findByRole('heading', { name: 'الخطاب صحيح' })).toBeInTheDocument();
    expect(session).not.toHaveBeenCalled();
    expect(screen.queryByRole('navigation', { name: 'القائمة الرئيسية' })).toBeNull();
  });
});
