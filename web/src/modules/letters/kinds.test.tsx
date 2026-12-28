import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LettersDb, createLettersDb, createLettersHandlers } from '@/mocks/lettersHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { LetterTemplatesPage } from './LetterTemplatesPage';

vi.setConfig({ testTimeout: 30_000 });

const READ = PERMISSION.lettersTemplateRead;
const MANAGE = [READ, PERMISSION.lettersTemplateManage];
const ALL = [...MANAGE, PERMISSION.payrollRunRead, PERMISSION.personalRead, PERMISSION.approvalsTypeManage];

function open(codes: string[] = ALL, { locale = 'ar', extra = [], setup }: { locale?: 'ar' | 'en'; extra?: RequestHandler[]; setup?: (db: LettersDb) => void } = {}) {
  const db = createLettersDb();
  setup?.(db);
  const types = http.get('*/v1/approvals/request-types', () => HttpResponse.json({ items: [{ id: 'type-1', code: 'letter', module: 'letters' }] }));
  const client = createMockApiClient([...extra, types, ...createLettersHandlers(db)]);
  const { user } = renderScreen(<LetterTemplatesPage />, { client, permissions: grantedPermissions(codes), locale });
  return { user, db };
}

/** The tab the preview opens in. */
function fakeTab() {
  const tab = { location: { href: '' }, close: vi.fn() };
  vi.spyOn(window, 'open').mockReturnValue(tab as unknown as Window);
  const blobs: Blob[] = [];
  vi.spyOn(URL, 'createObjectURL').mockImplementation((blob) => {
    blobs.push(blob as Blob);
    return 'blob:preview';
  });
  return { tab, blobs };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Letter kinds', () => {
  it('lists built-in and company kinds with state, versions and protected data', async () => {
    const { db } = open(ALL, {
      setup: (seed) => {
        seed.versions.find((version) => version.kind_code === 'SALARY_CERTIFICATE')!.body = '{{salary.total}}';
      },
    });
    const table = await screen.findByRole('table', { name: 'أنواع الخطابات' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + db.kinds.length);
    const salary = within(table).getByRole('rowheader', { name: /^تعريف بالراتب/ });
    expect(salary).toHaveTextContent('جاهز');
    expect(salary).toHaveTextContent('يطبع:الراتب');
    const own = within(table).getByRole('rowheader', { name: /^خطاب موقف سيارة/ }).closest('tr')!;
    expect(own).toHaveTextContent('خاص بالشركة');
    expect(own).toHaveTextContent('عربي: إصدار واحد');
    expect(screen.queryByRole('button', { name: /حذف/ })).toBeNull();
  });

  it('switches a letter off and on, and says what that does', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'إيقاف: خطاب موقف سيارة' }));
    expect(await screen.findByText(/أُوقف «خطاب موقف سيارة»: لا تُقبل طلبات جديدة/)).toBeInTheDocument();
    expect(db.kinds.find((kind) => kind.code === 'co_parking')!.enabled).toBe(false);
    await user.click(screen.getByRole('button', { name: 'تفعيل: خطاب موقف سيارة' }));
    await waitFor(() => expect(db.kinds.find((kind) => kind.code === 'co_parking')!.enabled).toBe(true));
  });

  it('says beside the letter that switching was refused', async () => {
    const refuse = http.patch('*/v1/letters/kinds/:code', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: 'r', details: [] } }, { status: 403 }));
    const { user } = open(ALL, { extra: [refuse] });
    await user.click(await screen.findByRole('button', { name: 'إيقاف: شهادة خبرة' }));
    const line = (await screen.findByRole('alert')).closest('tr')!;
    expect(within(line).getByText('شهادة خبرة')).toBeInTheDocument();
    expect(within(line).getByText('مفعّل')).toBeInTheDocument();
  });

  it('creates a training letter: question, fields, preview, both languages', async () => {
    const { tab, blobs } = fakeTab();
    const { user, db } = open(ALL, { locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New letter' }));
    const dialog = await screen.findByRole('dialog', { name: 'New letter' });
    const ui = within(dialog);
    await user.type(ui.getByLabelText(/^Arabic name/), 'خطاب تدريب');
    await user.type(ui.getByLabelText(/^English name/), 'Training letter');
    expect(ui.getByLabelText(/^Letter code/)).toHaveValue('co_training_letter');
    await user.click(ui.getByRole('button', { name: 'Add a question' }));
    await user.type(ui.getByLabelText(/^Question in Arabic/), 'الدورة');
    await user.type(ui.getByLabelText(/^Question in English/), 'Course');
    expect(await ui.findByRole('link', { name: /Open the approval path/ })).toHaveAttribute('href', '/admin/request-types/type-1?tab=paths');

    await user.type(await ui.findByLabelText(/^Letter title/), 'تدريب');
    await user.click(ui.getByLabelText(/^Letter text/));
    await user.click(ui.getByRole('button', { name: /employee\.name\}/ }));
    await user.click(ui.getByRole('button', { name: /request\.course/ }));
    await user.click(ui.getByRole('button', { name: 'Hire date (Hijri)' }));
    expect(ui.getByLabelText(/^Letter text/)).toHaveValue('{{employee.name}}{{request.course}}{{employee.hire_date.hijri}}');

    await user.click(ui.getByRole('button', { name: 'Preview PDF' }));
    await waitFor(() => expect(tab.location.href).toBe('blob:preview'));
    expect(blobs[0]!.type).toBe('application/pdf');

    // The English text is missing: its tab comes to the front with the problem.
    await user.click(ui.getByRole('button', { name: 'Create letter' }));
    expect(ui.getByRole('button', { name: 'English text' })).toHaveAttribute('aria-pressed', 'true');
    expect(ui.getAllByText('This field is required.')).toHaveLength(2);
    expect(db.kinds).toHaveLength(6);
    await user.type(ui.getByLabelText(/^Letter title/), 'Training');
    await user.type(ui.getByLabelText(/^Letter text/), 'Hello');
    await user.click(ui.getByRole('button', { name: 'Create letter' }));

    expect(await screen.findByText('Letter Training letter created.')).toBeInTheDocument();
    expect(db.kinds.at(-1)).toMatchObject({ code: 'co_training_letter', audience: null, answer_fields: [{ key: 'course', type: 'TEXT', options: [] }] });
    expect(screen.getByRole('rowheader', { name: /^Training letter/ })).toBeInTheDocument();
  });

  it('says that the code is taken', async () => {
    const { user } = open(ALL, { locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New letter' }));
    const ui = within(await screen.findByRole('dialog'));
    await user.type(ui.getByLabelText(/^Arabic name/), 'موقف');
    await user.type(ui.getByLabelText(/^English name/), 'Parking');
    for (const tab of ['Arabic text', 'English text']) {
      await user.click(await ui.findByRole('button', { name: tab }));
      await user.type(ui.getByLabelText(/^Letter title/), 'T');
      await user.type(ui.getByLabelText(/^Letter text/), 'B');
    }
    await user.click(ui.getByRole('button', { name: 'Create letter' }));
    expect(await ui.findByText('Another letter has this code. Write a different one.')).toBeInTheDocument();
    expect(ui.getByLabelText(/^Letter code/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('keeps a question whose field is still in the text, and says why', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'الإعدادات: خطاب موقف سيارة' }));
    const ui = within(await screen.findByRole('dialog'));
    expect(ui.getByLabelText(/^اسم الحقل في النص/)).toBeDisabled();
    await user.click(ui.getByRole('button', { name: 'أزل السؤال 1' }));
    await user.click(ui.getByRole('button', { name: 'حفظ' }));
    expect(await ui.findByText(/أزلت سؤالاً ما زال حقله مستخدماً/)).toBeInTheDocument();
    expect(db.kinds.at(-1)!.answer_fields).toHaveLength(1);
  });

  it('shows a limit on who may ask, and leaves it as it is', async () => {
    const sent: unknown[] = [];
    const spy = http.patch('*/v1/letters/kinds/:code', async ({ request }) => {
      sent.push(await request.clone().json());
    });
    const audience = { role_codes: ['employee'] };
    const { user, db } = open(ALL, { extra: [spy], setup: (seed) => (seed.kinds.at(-1)!.audience = audience) });
    await user.click(await screen.findByRole('button', { name: 'الإعدادات: خطاب موقف سيارة' }));
    const ui = within(await screen.findByRole('dialog'));
    expect(ui.getByText(/لا يمكن تغيير هذا التحديد من هذه الشاشة/)).toBeInTheDocument();
    await user.click(ui.getByRole('checkbox', { name: 'يستطيع الموظف طلبه لنفسه' }));
    await user.click(ui.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('تطلبه الموارد البشرية فقط')).toBeInTheDocument();
    expect(sent).toEqual([{ self_service: false }]);
    expect(db.kinds.at(-1)!.audience).toEqual(audience);
  });

  it('offers no name, question or date style on a built-in letter', async () => {
    const { user } = open([...MANAGE]);
    await user.click(await screen.findByRole('button', { name: 'الإعدادات: شهادة خبرة' }));
    const ui = within(await screen.findByRole('dialog'));
    expect(ui.getByRole('checkbox', { name: 'الغرض من الخطاب' })).toBeInTheDocument();
    expect(ui.queryByRole('textbox')).toBeNull();
    expect(ui.queryByRole('combobox')).toBeNull();
    // Without the right on request types the path is explained, not linked.
    expect(ui.queryByRole('link')).toBeNull();
    expect(ui.getByText('يضبطه من لديه صلاحية إدارة أنواع الطلبات.')).toBeInTheDocument();
  });
});

describe('Letter wording', () => {
  const BODY = /^نص الخطاب/;

  it('saves a new version of a company letter and lists the earlier one to read', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'النص العربي: خطاب موقف سيارة' }));
    const dialog = await screen.findByRole('dialog', { name: 'النص العربي من «خطاب موقف سيارة»' });
    const ui = within(dialog);
    const body = await ui.findByLabelText(BODY);
    expect(body).toHaveAttribute('dir', 'rtl');
    const save = ui.getByRole('button', { name: 'احفظ إصداراً جديداً' });
    expect(save).toBeDisabled();
    await user.clear(body);
    await user.type(body, 'نص {{{{bad.key}} <b>عريض</b>');
    expect(ui.getByRole('status')).toHaveTextContent('حقول غير معروفة: bad.key');
    await user.click(save);
    expect(ui.getByText(/في النص حقول غير معروفة: bad\.key/)).toBeInTheDocument();
    expect(db.versions.filter((version) => version.kind_code === 'co_parking' && version.language === 'AR')).toHaveLength(1);

    await user.clear(body);
    await user.type(body, '<b>عريض</b>');
    await user.click(save);
    expect(await screen.findByText('حُفظ النص العربي من «خطاب موقف سيارة»: الإصدار 2.')).toBeInTheDocument();
    expect(await screen.findByText('عربي: إصداران')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'النص العربي: خطاب موقف سيارة' }));
    const again = await screen.findByRole('dialog');
    const list = await within(again).findByRole('region', { name: 'الإصدارات' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(within(list).getByText('الإصدار 2')).toBeInTheDocument();
    // Letter text is never read as HTML.
    expect(within(list).getByText('<b>عريض</b>')).toBeInTheDocument();
    expect(list.querySelector('b')).toBeNull();
    expect(within(list).queryByRole('button')).toBeNull();
  });

  it('edits a built-in letter through its own route, without header, footer or date forms', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'النص العربي: تعريف بالراتب' }));
    const ui = within(await screen.findByRole('dialog'));
    const body = await ui.findByLabelText(BODY);
    expect(ui.queryByLabelText(/^نص أعلى الصفحة/)).toBeNull();
    expect(ui.queryByRole('button', { name: /\(هجري\)/ })).toBeNull();
    await user.clear(body);
    await user.click(ui.getByRole('button', { name: /salary\.total/ }));
    await user.click(ui.getByRole('button', { name: /gender:يعمل\|تعمل/ }));
    expect(body).toHaveValue('{{salary.total}}{{gender:يعمل|تعمل}}');
    expect(ui.getByText('يطبع هذا النص:')).toHaveTextContent('الراتب');
    await user.click(ui.getByRole('checkbox', { name: 'يمكن طلب الخطاب بهذه اللغة' }));
    await user.click(ui.getByRole('button', { name: 'احفظ إصداراً جديداً' }));
    expect(await screen.findByText('حُفظ النص العربي من «تعريف بالراتب».')).toBeInTheDocument();
    expect(db.templates.find((item) => item.letter_type === 'SALARY_CERTIFICATE' && item.language === 'AR')).toMatchObject({
      body: '{{salary.total}}{{gender:يعمل|تعمل}}',
      active: false,
    });
  });

  it('does not offer salary fields without the pay right, but accepts those already in the text', async () => {
    const { user } = open(MANAGE, {
      setup: (db) => {
        db.versions.find((version) => version.kind_code === 'co_parking' && version.language === 'AR')!.body = 'راتبه {{salary.total}}';
      },
    });
    await user.click(await screen.findByRole('button', { name: 'النص العربي: خطاب موقف سيارة' }));
    const ui = within(await screen.findByRole('dialog'));
    await ui.findByLabelText(BODY);
    expect(ui.queryByRole('button', { name: /salary\./ })).toBeNull();
    expect(ui.queryByRole('group', { name: 'الراتب' })).toBeNull();
    expect(ui.getByText(/حقول الراتب غير معروضة/)).toBeInTheDocument();
    expect(ui.queryByText('حقول غير معروفة:')).toBeNull();
  });

  it('closes the empty tab and tells why when the preview is refused', async () => {
    const { tab } = fakeTab();
    const limit = http.post('*/v1/letters/preview', () => HttpResponse.json({ error: { code: 'RATE_LIMITED', message: '', request_id: 'r', details: [] } }, { status: 429 }));
    const { user } = open(ALL, { extra: [limit] });
    await user.click(await screen.findByRole('button', { name: 'النص العربي: خطاب موقف سيارة' }));
    const ui = within(await screen.findByRole('dialog'));
    await user.click(await ui.findByRole('button', { name: 'معاينة PDF' }));
    expect(await ui.findByText(/طلبات كثيرة في وقت قصير/)).toBeInTheDocument();
    expect(tab.close).toHaveBeenCalled();
    expect(tab.location.href).toBe('');
  });

  it('shows only the versions without the manage right', async () => {
    const { user } = open([READ]);
    await user.click(await screen.findByRole('button', { name: 'النص العربي: خطاب موقف سيارة' }));
    expect(screen.queryByRole('button', { name: /خطاب جديد|^إيقاف|^الإعدادات/ })).toBeNull();
    const ui = within(await screen.findByRole('dialog'));
    expect(await ui.findByText('الإصدار 1')).toBeInTheDocument();
    expect(ui.queryByRole('textbox')).toBeNull();
    expect(ui.queryByRole('button', { name: /احفظ|معاينة/ })).toBeNull();
  });
});

describe('Letter kinds states', () => {
  it('shows the empty, denied and failed states', async () => {
    const answer = (status: number, code: string) => http.get('*/v1/letters/kinds', () => HttpResponse.json({ error: { code, message: '', request_id: 'r', details: [] } }, { status }));
    open(ALL, { setup: (db) => (db.kinds = []) });
    expect(await screen.findByText('لا توجد أنواع خطابات')).toBeInTheDocument();
    open([], { extra: [answer(403, 'FORBIDDEN')] });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    open(ALL, { extra: [answer(500, 'INTERNAL')] });
    expect(await screen.findByRole('button', { name: /حاول مرة أخرى|إعادة المحاولة/ })).toBeInTheDocument();
  });
});
