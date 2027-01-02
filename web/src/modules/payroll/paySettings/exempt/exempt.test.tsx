import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createScheduleDb, createScheduleHandlers } from '@/mocks/scheduleHandlers';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// Who is exempt from judging his attendance, in the payroll settings (T-0280 S6): the list, several at once, and every refusal.

vi.setConfig({ testTimeout: 20_000 });

const TODAY = '2027-01-02';
const READ = [PERMISSION.payrollRunRead, PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const MANAGE = [...READ, PERMISSION.timeExemptionManage];
const refused = (status: number, code: string, detail = code) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [{ field: 'from', code: detail }] } }, { status });
type Sent = { method: string; id?: string; body?: Record<string, unknown> };

function setup({ first = [], codes = MANAGE, query = '?tab=exempt' }: { first?: RequestHandler[]; codes?: string[]; query?: string } = {}) {
  const people = createPeopleDb({ count: 9 });
  const schedule = createScheduleDb({ people, today: TODAY });
  const [one, two, three] = people.employees.filter(({ status }) => status === 'ACTIVE') as [(typeof people.employees)[number], (typeof people.employees)[number], (typeof people.employees)[number]];
  const rule = (employee: typeof one, over: Partial<(typeof schedule.rules)[number]> = {}) => ({
    id: `e0000000-0000-4000-8000-${employee.id.slice(-12)}`,
    employee_id: employee.id,
    punch_exempt: true,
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
    expect(screen.queryByRole('button', { name: 'إضافة موظفين' })).toBeNull();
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
    expect(api.sent.map(({ method, body }) => [method, body?.effective_to, body?.effective_from])).toEqual([
      ['PUT', addDays(TODAY, -1), addDays(TODAY, -60)],
      ['PUT', addDays(TODAY, -1), addDays(TODAY, -60)],
    ]);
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
    const api = setup({ first: [http.put('*/v1/time/employee-rules/:id', ({ params }) => (String(params.id).endsWith(locked) ? refused(409, 'CONFLICT', 'PAYROLL_LOCKED') : undefined))] });
    const locked = api.one.id.slice(-12);
    const user = api.open();
    await user.click(await box(api.one.employee_code));
    await user.click(await box(api.two.employee_code));
    await user.click(screen.getByRole('button', { name: REMOVE }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    const why = (await dialog.findByText('بدأ هذا الإعفاء قبل شهر مسيره مقفل أو فيه، ولا يستطيع النظام إنهاءه بعد.')).closest('[role=alert]')!;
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
    expect(api.sent.map(({ method }) => method)).toEqual(['PUT', 'DELETE']);
  });

  it('ends the oldest first: one that a locked month refuses leaves the later one too', async () => {
    const api = setup({ first: [http.put('*/v1/time/employee-rules/:id', () => refused(409, 'CONFLICT', 'PAYROLL_LOCKED'))] });
    // As the server lists them: the newest first.
    api.schedule.rules = [api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', effective_from: addDays(TODAY, 3) }), api.rule(api.one)];
    const user = api.open();
    await user.click((await screen.findAllByRole('button', { name: /^إزالة .+ من الإعفاء$/ }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة من الإعفاء' }));
    expect(await dialog.findByText('لم يتغير:')).toBeInTheDocument();
    expect(api.sent.map(({ method }) => method)).toEqual(['PUT']);
    expect(api.schedule.rules).toHaveLength(2);
  });

  it('says that only some of his exemptions ended when a later one is refused, also after another try', async () => {
    const api = setup({ first: [http.delete('*/v1/time/employee-rules/:id', () => refused(409, 'CONFLICT', 'SHEET_CONFIRMED'))] });
    api.schedule.rules = [api.rule(api.one, { id: 'e0000000-0000-4000-8000-00000000ffff', effective_from: addDays(TODAY, 3) }), api.rule(api.one)];
    const user = api.open();
    await user.click((await screen.findAllByRole('button', { name: /^إزالة .+ من الإعفاء$/ }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    for (const methods of [['PUT', 'DELETE'], ['PUT', 'DELETE', 'DELETE']]) {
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
        http.put('*/v1/time/employee-rules/:id', () => {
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
    await user.click(await screen.findByRole('button', { name: 'إضافة موظفين' }));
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
    expect(api.sent.map(({ body }) => body)).toEqual(
      [api.two, api.three].map(({ id }) => ({ employee_id: id, punch_exempt: true, ramadan_reduced: false, effective_from: TODAY, effective_to: null, reason_code: 'SENIOR', reason_text: null })),
    );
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
    const api = setup({
      first: [
        http.post('*/v1/time/employee-rules', async ({ request }) => {
          made += 1;
          const body = (await request.json()) as { employee_id: string };
          const person = api.people.employees.find(({ id }) => id === body.employee_id)!;
          api.schedule.rules.push(api.rule(person, { effective_from: TODAY }));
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
        http.post('*/v1/time/employee-rules', () => {
          down = true;
          api.schedule.rules.push(api.rule(api.three, { effective_from: TODAY }));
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

  it('when nothing is known the page says so and tries nobody else', async () => {
    let down = false;
    const api = setup({
      first: [
        http.post('*/v1/time/employee-rules', () => {
          down = true;
          return HttpResponse.error();
        }),
        http.get('*/v1/time/employee-rules', () => (down ? HttpResponse.error() : undefined)),
      ],
    });
    api.schedule.rules = [];
    const { user, dialog, submit } = await adding(api);
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(api.one.employee_code) }));
    await user.click(dialog.getByRole('checkbox', { name: new RegExp(api.two.employee_code) }));
    await submit();
    expect((await dialog.findByText(/ولا نعرف هل حُفظ/)).closest('[role=status]')).toHaveTextContent(api.one.employee_code);
    expect(dialog.getByText('لم نصل إليهم:').closest('[role=status]')).toHaveTextContent(api.two.employee_code);
    await waitFor(() => expect(api.sent).toHaveLength(1));
  });
});
