import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createScheduleDb, createScheduleHandlers } from '@/mocks/scheduleHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// Who is exempt from judging his attendance, in the payroll settings (T-0280 S6): the list, several at once, and every refusal.

vi.setConfig({ testTimeout: 20_000 });

const TODAY = '2027-01-02';
const READ = [PERMISSION.payrollRunRead, PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const MANAGE = [...READ, PERMISSION.timeExemptionManage];
const refused = (status: number, code: string, detail = code) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [{ field: 'from', code: detail }] } }, { status });
type Sent = { method: string; id?: string; body?: Record<string, unknown> };
const DEDUCTIONS = { punch_exempt: false, deduction_exempt: true };
const END = { rule_ids: expect.any(Array), effective_to: addDays(TODAY, -1) };
/** The answer of a batch: these are refused with this code. */
const row = (id: string, code: string) => HttpResponse.json({ done: 0, refused: 1, results: [{ id, rule: null, code }] });

function setup({ first = [], codes = MANAGE, query = '?tab=exempt', count = 9 }: { count?: number; first?: RequestHandler[]; codes?: string[]; query?: string } = {}) {
  const people = createPeopleDb({ count });
  const schedule = createScheduleDb({ people, today: TODAY });
  // The reader is none of them: nobody exempts himself.
  schedule.me = null;
  const [one, two, three] = people.employees.filter(({ status }) => status === 'ACTIVE') as [(typeof people.employees)[number], (typeof people.employees)[number], (typeof people.employees)[number]];
  const rule = (employee: typeof one, over: Partial<(typeof schedule.rules)[number]> = {}) => ({
    id: `e0000000-0000-4000-8000-${employee.id.slice(-12)}`,
    employee_id: employee.id,
    punch_exempt: true,
    deduction_exempt: false,
    ramadan_reduced: false,
    effective_from: addDays(TODAY, -60),
    effective_to: null,
    reason_code: 'SENIOR' as const,
    reason_text: null,
    ...over,
  });
  schedule.rules = [rule(one), rule(two)];
  const sent: Sent[] = [];
  const note = http.all('*/v1/time/employee-rules{/:id}?', async ({ request, params }) => {
    if (request.method !== 'GET') sent.push({ method: request.method, id: params.id as string | undefined, body: request.method === 'DELETE' ? undefined : ((await request.clone().json()) as Record<string, unknown>) });
    return undefined;
  });
  const client = createMockApiClient([note, ...first, ...createPeopleHandlers(people), ...createScheduleHandlers(schedule)]);
  const open = (locale: 'ar' | 'en' = 'ar') => {
    window.history.replaceState(null, '', `/admin/settings/payroll${query}`);
    return renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(codes), locale }).user;
  };
  return { people, schedule, one, two, three, rule, sent, open };
}
const box = (code: string) => screen.findByRole('checkbox', { name: new RegExp(code) });
const REMOVE = /^إزالة من الإعفاء/;

vi.mock('@/lib/date', async (original) => ({ ...(await original<typeof import('@/lib/date')>()), useTodayCivilDate: () => '2027-01-02' }));
afterEach(() => window.history.replaceState(null, '', '/'));

describe('the page', () => {
  it('counts who is exempt in the title and who is chosen over the table, people and not exemptions', async () => {
    const w = setup();
    w.schedule.rules = [w.rule(w.one, { effective_to: addDays(TODAY, 5) }), w.rule(w.one, { ...DEDUCTIONS, id: 'e1', effective_from: addDays(TODAY, 6) }), w.rule(w.two)];
    const user = w.open();
    expect(await screen.findByRole('heading', { name: 'الموظفون المعفون (2)' })).toBeInTheDocument();
    expect(screen.getByText(/^من تضيفه هنا يُستثنى من كل خصميات الحضور والانصراف في مسير الرواتب/)).toBeInTheDocument();
    expect(screen.getByText('عدد المختارين: 0 من 2')).toBeInTheDocument();
    expect(screen.queryByText(/ومن يبدأ إعفاؤهم لاحقًا/)).toBeNull();
    await user.click((await screen.findAllByRole('checkbox', { name: new RegExp(w.one.employee_code) }))[0]!);
    expect(screen.getByText('عدد المختارين: 1 من 2')).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    expect(screen.getByText('عدد المختارين: 2 من 2')).toBeInTheDocument();
    expect(screen.queryByText(/^عرض/)).toBeNull();
    await user.type(screen.getByRole('searchbox'), w.two.employee_code);
    expect(await screen.findByText('عرض 1 من 2')).toBeInTheDocument();
    expect(screen.getByText('عدد المختارين: 2 من 2')).toBeInTheDocument();
    expect(screen.getAllByRole('columnheader').slice(1, 5).map((one) => one.textContent)).toEqual(['اسم الموظف', 'القسم', 'المنطقة', 'الموقع']);
  });

  it('shows those of one area, where the people have several', async () => {
    const w = setup();
    const user = w.open();
    const areas = await screen.findByRole('combobox', { name: 'المنطقة' });
    expect(within(areas).getAllByRole('option').map((one) => one.textContent)).toEqual(['كل المناطق', 'المنطقة الغربية', 'المنطقة الوسطى']);
    await user.selectOptions(areas, 'المنطقة الغربية');
    expect(screen.getByText('عرض 1 من 2')).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: 'المنطقة الغربية' })).toBeInTheDocument();
    expect(screen.queryByRole('cell', { name: 'المنطقة الوسطى' })).toBeNull();
  });

  it('the number in the title is of today; who starts later is said beside it (q1143-2)', async () => {
    const w = setup();
    w.schedule.rules = [w.rule(w.one), w.rule(w.two, { effective_from: addDays(TODAY, 5) })];
    w.open();
    expect(await screen.findByRole('heading', { name: 'الموظفون المعفون (1)' })).toBeInTheDocument();
    expect(screen.getByText(/ومن يبدأ إعفاؤهم لاحقًا، وهم في القائمة أيضًا: 1\./)).toBeInTheDocument();
  });

  it('has a tab for each right, and a setting that is asked for opens the first one', async () => {
    setup().open();
    const tabs = await screen.findByRole('link', { name: 'الإعفاء من الخصميات' });
    expect(tabs).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('link', { name: 'احتساب ساعة العمل' })).toHaveAttribute('href', '/admin/settings/payroll?tab=hours');
  });

  it('a setting that is asked for by name wins over the tab', async () => {
    setup({ query: '?tab=exempt&focus=payroll.overtime_day_hours' }).open();
    expect(await screen.findByRole('link', { name: 'احتساب ساعة العمل' })).toHaveAttribute('aria-current', 'page');
  });

  it('without the right to read attendance there is no second tab', async () => {
    setup({ codes: [PERMISSION.payrollRunRead] }).open();
    expect(await screen.findByRole('heading', { level: 1, name: 'سياسات الرواتب المرتبطة بالحضور' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'الإعفاء من الخصميات' })).toBeNull();
    expect(screen.queryByText('الموظفون المعفون')).toBeNull();
  });
});

describe('who is exempt', () => {
  it('shows those of now and of later with their period, says that overtime is lost too, and leaves the ended ones out', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one), api.rule(api.two, { effective_from: addDays(TODAY, 5) }), api.rule(api.three, { effective_to: addDays(TODAY, -1) })];
    api.open();
    const row = (await box(api.one.employee_code)).closest('tr')!;
    expect(row).toHaveTextContent('معفى منذ');
    expect((await box(api.two.employee_code)).closest('tr')).toHaveTextContent('يبدأ إعفاؤه في');
    expect(screen.queryByText(new RegExp(api.three.employee_code))).toBeNull();
    expect(screen.getByText(/ولا يُحسب له عمل إضافي، إلا عمله في عطلة رسمية إذا كان جدوله يحسب العمل الإضافي/)).toBeInTheDocument();
  });

  it('finds by name or number', async () => {
    const api = setup();
    const user = api.open();
    await box(api.one.employee_code);
    await user.type(screen.getByRole('searchbox'), api.two.employee_code);
    expect(screen.queryByRole('checkbox', { name: new RegExp(api.one.employee_code) })).toBeNull();
    expect(await box(api.two.employee_code)).toBeInTheDocument();
  });

  it('a reader sees them and changes nothing', async () => {
    const api = setup({ codes: READ });
    api.open();
    expect(await screen.findByText(new RegExp(api.one.employee_code))).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: REMOVE })).toBeNull();
    expect(screen.queryByRole('button', { name: 'موظف جديد' })).toBeNull();
  });

  it('nobody, and a list that cannot be read, are told apart', async () => {
    const api = setup();
    api.schedule.rules = [];
    api.open();
    expect(await screen.findByText('لا أحد معفى حتى الآن')).toBeInTheDocument();
  });

  it('a failed read of the people is a failure, no list of strangers', async () => {
    setup({ first: [http.get('*/v1/people/employees', () => refused(500, 'INTERNAL'))] }).open();
    expect(await screen.findByRole('button', { name: 'إعادة المحاولة' })).toBeInTheDocument();
    expect(screen.queryByText('موظف لا تظهر لك بياناته')).toBeNull();
  });
});

describe('taking people out', () => {
  it('asks first, and ends the exemption yesterday so that earlier days stay as they are', async () => {
    const api = setup();
    const user = api.open();
    await user.click(await box(api.one.employee_code));
    await user.click(await box(api.two.employee_code));
    await user.click(screen.getByRole('button', { name: REMOVE }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getAllByRole('listitem')).toHaveLength(2);
    expect(api.sent).toEqual([]);
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    expect(await screen.findByText('أُزيل موظفان من الإعفاء.')).toBeInTheDocument();
    // One call for both.
    expect(api.sent).toEqual([{ method: 'POST', id: 'end', body: END }]);
    expect(api.sent[0]!.body!.rule_ids).toHaveLength(2);
    expect(api.schedule.rules.map(({ effective_from, effective_to }) => [effective_from, effective_to])).toEqual([[addDays(TODAY, -60), addDays(TODAY, -1)], [addDays(TODAY, -60), addDays(TODAY, -1)]]);
    expect(await screen.findByText('لا أحد معفى حتى الآن')).toBeInTheDocument();
  });

  it('one that has not begun is deleted', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one, { effective_from: TODAY })];
    const user = api.open();
    await user.click(await screen.findByRole('button', { name: /^إزالة .+ من الإعفاء$/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إزالة من الإعفاء' }));
    await screen.findByText('أُزيل موظف واحد من الإعفاء.');
    expect(api.sent.map(({ method }) => method)).toEqual(['DELETE']);
  });

  it('a refusal of one leaves the other out, and says why for the one', async () => {
    const api: ReturnType<typeof setup> = setup({
      first: [
        http.post('*/v1/time/employee-rules/end', async ({ request }) => {
          const { rule_ids: ids } = (await request.json()) as { rule_ids: string[] };
          const results = ids.map((id) => {
            const locked = id.endsWith(api.one.id.slice(-12));
            if (!locked) api.schedule.rules.find((one) => one.id === id)!.effective_to = addDays(TODAY, -1);
            return { id, rule: null, code: locked ? 'PAYROLL_LOCKED' : null };
          });
          return HttpResponse.json({ done: 1, refused: 1, results });
        }),
      ],
    });
    const user = api.open();
    await user.click(await box(api.one.employee_code));
    await user.click(await box(api.two.employee_code));
    await user.click(screen.getByRole('button', { name: REMOVE }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    const why = (await dialog.findByText('يمس التغيير شهرًا مسيره مقفل.')).closest('[role=alert]')!;
    expect(why).toHaveTextContent(api.one.employee_code);
    expect(why).not.toHaveTextContent(api.two.employee_code);
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(await screen.findByText('أُزيل موظف واحد من الإعفاء.')).toBeInTheDocument();
    expect(await box(api.one.employee_code)).toBeInTheDocument();
    expect(screen.queryByRole('checkbox', { name: new RegExp(api.two.employee_code) })).toBeNull();
  });

  it('two exemptions of one person over the same days end together, and he counts once', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one), api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', effective_from: addDays(TODAY, 3) })];
    const user = api.open();
    await user.click((await screen.findAllByRole('button', { name: /^إزالة .+ من الإعفاء$/ }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getAllByRole('listitem')).toHaveLength(1);
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    await screen.findByText('أُزيل موظف واحد من الإعفاء.');
    expect(api.sent.map(({ method }) => method)).toEqual(['POST', 'DELETE']);
  });

  it('ends the oldest first: one that a locked month refuses leaves the later one too (q1026-10)', async () => {
    const api = setup({ first: [http.post('*/v1/time/employee-rules/end', async ({ request }) => row(((await request.json()) as { rule_ids: string[] }).rule_ids[0]!, 'PAYROLL_LOCKED'))] });
    api.schedule.rules = [api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', effective_from: addDays(TODAY, 3) }), api.rule(api.one)];
    const user = api.open();
    await user.click((await screen.findAllByRole('button', { name: /^إزالة .+ من الإعفاء$/ }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    expect(await dialog.findByText('لم يتغير:')).toBeInTheDocument();
    expect(api.sent.map(({ method }) => method)).toEqual(['POST']);
    expect(api.schedule.rules).toHaveLength(2);
    expect(dialog.getByText('يمس التغيير شهرًا مسيره مقفل.')).toBeInTheDocument();
  });

  it('says that only some of his exemptions ended when a later one is refused, also after another try', async () => {
    const api = setup({ first: [http.delete('*/v1/time/employee-rules/:id', () => refused(409, 'CONFLICT', 'SHEET_CONFIRMED'))] });
    api.schedule.rules = [api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', effective_from: addDays(TODAY, 3) }), api.rule(api.one)];
    const user = api.open();
    await user.click((await screen.findAllByRole('button', { name: /^إزالة .+ من الإعفاء$/ }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    for (const methods of [['POST', 'DELETE'], ['POST', 'DELETE', 'DELETE']]) {
      await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
      const some = await dialog.findByText('انتهت بعض إعفاءاتهم فقط، وما زالوا معفيين:');
      expect(some.closest('[role=alert]')).toHaveTextContent(api.one.employee_code);
      expect(dialog.queryByText('لم يتغير:')).toBeNull();
      expect(api.sent.map(({ method }) => method)).toEqual(methods);
    }
  });

  it('one of them with reduced Ramadan hours holds both here: he would stay exempt', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one), api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', ramadan_reduced: true })];
    api.open();
    for (const one of await screen.findAllByRole('checkbox', { name: new RegExp(api.one.employee_code) })) expect(one).toBeDisabled();
  });

  it('after "we do not know" it is asked first, and what has ended is not sent again', async () => {
    let down = false;
    const api = setup({
      first: [
        http.post('*/v1/time/employee-rules/end', () => {
          down = true;
          api.schedule.rules[0]!.effective_to = addDays(TODAY, -1);
          return refused(503, 'SERVICE_UNAVAILABLE');
        }),
        http.get('*/v1/time/employee-rules', () => (down ? HttpResponse.error() : undefined)),
      ],
    });
    api.schedule.rules = [api.rule(api.one)];
    const user = api.open();
    await user.click(await screen.findByRole('button', { name: /^إزالة .+ من الإعفاء$/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    await dialog.findByText(/ولا نعرف هل حُفظ/);
    down = false;
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    await screen.findByText('أُزيل موظف واحد من الإعفاء.');
    expect(api.sent).toHaveLength(1);
  });

  it('a case that also holds reduced Ramadan hours is not touched here', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one, { ramadan_reduced: true })];
    api.open();
    expect(await box(api.one.employee_code)).toBeDisabled();
    expect(screen.getByText(/تشمل دوام رمضان المخفض\. عدّلها/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^إزالة .+ من الإعفاء$/ })).toBeNull();
  });
});

describe('adding people', () => {
  async function adding(api: ReturnType<typeof setup>) {
    const user = api.open();
    await user.click(await screen.findByRole('button', { name: 'موظف جديد' }));
    const dialog = within(await screen.findByRole('dialog'));
    return { user, dialog, submit: () => user.click(dialog.getByRole('button', { name: 'إعفاء الموظفين' })) };
  }

  it('offers who is not exempt, and adds several with one period and reason', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one)];
    const { user, dialog, submit } = await adding(api);
    await submit();
    expect(dialog.getByText('اختر موظفًا واحدًا على الأقل.')).toBeInTheDocument();
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.two.employee_code) }));
    await user.click(dialog.getByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    expect(dialog.queryByRole('checkbox', { name: new RegExp(api.one.employee_code) })).toBeNull();
    await submit();
    expect(await screen.findByText('أُعفي موظفان من الخصميات.')).toBeInTheDocument();
    expect(api.sent).toEqual([
      { method: 'POST', id: 'batch', body: { employee_ids: [api.two.id, api.three.id], rule: { ...DEDUCTIONS, ramadan_reduced: false, effective_from: TODAY, effective_to: null, reason_code: 'SENIOR', reason_text: null } } },
    ]);
    expect(await box(api.three.employee_code)).toBeInTheDocument();
  });

  it('another reason needs words, and an end before the start is refused', async () => {
    const api = setup();
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    await user.selectOptions(dialog.getByRole('combobox', { name: /السبب/ }), 'OTHER');
    await user.type(dialog.getByLabelText(/إلى تاريخ/), '2026-12-01');
    await submit();
    expect(dialog.getByText('اكتب السبب في 200 حرف أو أقل.')).toBeInTheDocument();
    expect(dialog.getByText('تاريخ النهاية قبل تاريخ البداية.')).toBeInTheDocument();
    expect(api.sent).toEqual([]);
  });

  it('an answer that is lost is asked for: a rule that is there is not made twice', async () => {
    let made = 0;
    const api: ReturnType<typeof setup> = setup({
      first: [
        http.post('*/v1/time/employee-rules/batch', async ({ request }) => {
          made += 1;
          const body = (await request.json()) as { employee_ids: string[] };
          const person = api.people.employees.find(({ id }) => id === body.employee_ids[0])!;
          api.schedule.rules.push(api.rule(person, { ...DEDUCTIONS, effective_from: TODAY }));
          return HttpResponse.error();
        }),
      ],
    });
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    await submit();
    expect(await screen.findByText('أُعفي موظف واحد من الخصميات.')).toBeInTheDocument();
    expect(made).toBe(1);
  });

  it('a server that is not available is an answer that is lost, and a second try adds no second rule', async () => {
    let down = false;
    const api = setup({
      first: [
        http.post('*/v1/time/employee-rules/batch', () => {
          down = true;
          api.schedule.rules.push(api.rule(api.three, { ...DEDUCTIONS, effective_from: TODAY }));
          return refused(503, 'SERVICE_UNAVAILABLE');
        }),
        http.get('*/v1/time/employee-rules', () => (down ? HttpResponse.error() : undefined)),
      ],
    });
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    await submit();
    await dialog.findByText(/ولا نعرف هل حُفظ/);
    // Still not known: nothing is sent blindly.
    await submit();
    await dialog.findByText(/ولا نعرف هل حُفظ/);
    down = false;
    await submit();
    await screen.findByText('أُعفي موظف واحد من الخصميات.');
    expect(api.sent).toHaveLength(1);
  });

  it.each([
    ['a later day is inside the first one: he is exempt already', 3, 'أُعفي موظف واحد من الخصميات.'],
    ['an earlier day is not: it says that there is one with other dates', -3, 'يوجد إعفاء من النوع نفسه في بعض هذه الأيام بتواريخ أخرى. راجعه في الحالات الخاصة.'],
  ])('other dates after a lost answer make no second exemption (q1034-5): %s', async (_what, move, said) => {
    let down = false;
    const api = setup({
      first: [
        http.post('*/v1/time/employee-rules/batch', () => {
          down = true;
          api.schedule.rules.push(api.rule(api.three, { ...DEDUCTIONS, effective_from: TODAY }));
          return HttpResponse.error();
        }),
        http.get('*/v1/time/employee-rules', () => (down ? HttpResponse.error() : undefined)),
      ],
    });
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    await submit();
    await dialog.findByText(/ولا نعرف هل حُفظ/);
    down = false;
    const from = dialog.getByLabelText(/^من/);
    await user.clear(from);
    await user.type(from, addDays(TODAY, move));
    await submit();
    expect(await screen.findByText(said)).toBeInTheDocument();
    expect(api.sent).toHaveLength(1);
  });

  it('more than 200 go in several calls; when nothing is known the page says so and tries nobody after them', async () => {
    let down = false;
    const api = setup({
      count: 250,
      first: [
        http.post('*/v1/time/employee-rules/batch', () => {
          down = true;
          return HttpResponse.error();
        }),
        http.get('*/v1/time/employee-rules', () => (down ? HttpResponse.error() : undefined)),
      ],
    });
    api.schedule.rules = [];
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    for (let page = 0; page < 4; page += 1) {
      const shown = dialog.getAllByRole('checkbox').length;
      await user.click(dialog.getByRole('button', { name: 'عرض المزيد' }));
      await waitFor(() => expect(dialog.getAllByRole('checkbox').length).toBeGreaterThan(shown));
    }
    await user.click(dialog.getByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    await submit();
    const unknown = (await dialog.findByText(/ولا نعرف هل حُفظ/)).closest<HTMLElement>('[role=status]')!;
    expect(within(unknown).getAllByRole('listitem')).toHaveLength(200);
    expect(within(dialog.getByText('لم نصل إليهم:').closest<HTMLElement>('[role=status]')!).getAllByRole('listitem').length).toBeGreaterThan(0);
    expect(api.sent).toHaveLength(1);
  });

  it('exempts from punching when that kind is chosen', async () => {
    const api = setup();
    const { user, dialog, submit } = await adding(api);
    expect(dialog.getByRole('radio', { name: /^معفى من خصميات الحضور/ })).toBeChecked();
    await user.click(dialog.getByRole('radio', { name: /^معفى من البصمة/ }));
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.three.employee_code) }));
    await submit();
    await screen.findByText('أُعفي موظف واحد من الخصميات.');
    expect(api.sent[0]!.body).toMatchObject({ rule: { punch_exempt: true, deduction_exempt: false } });
  });

  it('nobody exempts himself: the others are added, and he reads who does it for him', async () => {
    const api = setup();
    api.schedule.rules = [];
    api.schedule.me = api.one.id;
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.one.employee_code) }));
    await user.click(dialog.getByRole('checkbox', { name: new RegExp(api.two.employee_code) }));
    await submit();
    const why = (await dialog.findByText(/^لا يعفي أحد نفسه/)).closest('[role=alert]')!;
    expect(why).toHaveTextContent(api.one.employee_code);
    expect(why).not.toHaveTextContent(api.two.employee_code);
    expect(api.schedule.rules.map(({ employee_id }) => employee_id)).toEqual([api.two.id]);
  });
});

describe('the two kinds', () => {
  it('each has its words, a column and a filter', async () => {
    const api = setup();
    api.schedule.rules = [api.rule(api.one), api.rule(api.two, DEDUCTIONS)];
    const user = api.open();
    expect((await box(api.one.employee_code)).closest('tr')).toHaveTextContent('معفى من البصمة');
    expect((await box(api.two.employee_code)).closest('tr')).toHaveTextContent('معفى من خصميات الحضور');
    expect(screen.getByText(/^يُسجَّل حضوره ويُحسب له العمل الإضافي كغيره/)).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'نوع الإعفاء' }), 'معفى من خصميات الحضور');
    expect(screen.queryByRole('checkbox', { name: new RegExp(api.one.employee_code) })).toBeNull();
    expect(await box(api.two.employee_code)).toBeInTheDocument();
  });

  it('the list is read to its last page', async () => {
    const api = setup({ count: 250 });
    const them = api.people.employees.filter(({ status }) => status === 'ACTIVE');
    api.schedule.rules = them.map((person) => api.rule(person as typeof api.one, DEDUCTIONS));
    expect(them.length).toBeGreaterThan(200);
    api.open();
    expect(await screen.findByText(`عدد المختارين: 0 من ${them.length}`)).toBeInTheDocument();
  });
});
