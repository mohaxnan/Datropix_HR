import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EMPTY_DRAFT, addable, parseValue, runInTheWay, unitOf, waysToClose, withKept, withStart, withTyped, withoutRefused } from './correctionModel';
import { CorrectPayslipPage } from './CorrectPayslipPage';
import { CorrectionsPage } from './CorrectionsPage';
import { PAYROLL_PATHS, readCorrectPath } from './paths';
import { payrollApi } from './payrollApi';
import type { PayslipCorrection } from './payrollTypes';
import { PayslipPage } from './PayslipPage';

vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead]);
const READER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]);
const REASON = 'بدل الاتصال لم يُصرف في هذا الشهر';

/** Last month is locked, this month is open; the first person of the locked run is corrected. */
function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 4 });
  const db = createPayrollDb({ people });
  const locked = db.runs.find(({ status }) => status === 'LOCKED')!;
  const next = db.runs.find(({ status }) => status === 'DRAFT')!;
  const slip = db.payslips.get(locked.id)![0]!;
  const person = people.employees.find(({ id }) => id === slip.employee_id)!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  /** A repaired mistake: an allowance of 300 that was missing in the locked month. */
  const repair = () =>
    db.components.push({
      id: '91000000-0000-4000-8000-0000000aaaaa',
      employee_id: person.id,
      code: 'PHONE_LINE',
      name_ar: 'بدل الاتصال',
      name_en: 'Phone',
      amount: 30_000,
      effective_from: '2026-01-01',
      effective_to: null,
      created_at: '2026-01-01T00:00:00Z',
    });
  const form = (permissions = HR) => renderScreen(<CorrectPayslipPage runId={locked.id} employeeId={person.id} />, { client, permissions });
  /** Saves one correction through the API: 100 riyals more, or days taken off with consent. */
  async function saved(line: { code: string; amount?: number; days?: number } = { code: 'BONUS', amount: 10_000 }, consent: string | null = null) {
    const draft = { start_from: 'PAID' as const, keep: [], lines: [line] };
    const preview = await payrollApi.previewCorrection(client, locked.id, person.id, draft);
    await payrollApi.createCorrection(client, locked.id, person.id, { draft, check: preview.data!.check, reason: REASON, consent_on: consent });
    return db.fixes.at(-1)!;
  }
  return { db, people, client, locked, next, slip, person, repair, form, saved };
}

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

beforeEach(() => {
  setWidth(true);
  window.history.replaceState(null, '', '/payroll/runs/x');
});
afterEach(() => vi.restoreAllMocks());

const SAVE = 'احفظ التصحيح';
const typeReason = (user: ReturnType<typeof renderScreen>['user']) => user.type(screen.getByLabelText(/سبب التصحيح/), REASON);

describe('correcting a locked payslip (T-0203)', () => {
  it.each([true, false])('says when his insurance facts of that month have changed: %s (T-0291)', async (insurance_fact_changed) => {
    const inner = setup();
    const api = setup([
      http.post('*/v1/payroll/runs/:run/payslips/:employee/corrections/preview', async ({ request }) => {
        const body = (await request.clone().json()) as Parameters<typeof payrollApi.previewCorrection>[3];
        const answer = await payrollApi.previewCorrection(inner.client, inner.locked.id, inner.person.id, body);
        return HttpResponse.json({ ...answer.data, insurance_fact_changed });
      }),
    ]);
    api.form();
    await screen.findByRole('heading', { name: 'ما في القسيمة والصحيح' });
    expect(screen.queryAllByText(/^بيانات الموظف في التأمينات لهذا الشهر غير التي/)).toHaveLength(insurance_fact_changed ? 1 : 0);
  });

  it('offers to start from the payslip when a formula cannot be worked out with the data of today', async () => {
    const api = setup();
    api.repair();
    api.db.payItems.settings.set('PHONE_LINE', new Map([['', { version: 1, calculation: 'FORMULA', formula: [{ type: 'NUMBER', value: '1' }, { type: 'OPERATOR', name: 'MINUS' }, { type: 'VARIABLE', key: 'BASIC_SALARY' }] }]]));
    const { user } = api.form();
    const said = await screen.findByRole('alert');
    expect(said).toHaveTextContent(/لا يمكن حساب معادلة أحد بدلاته لذلك الشهر/);
    await user.click(within(said).getByRole('button', { name: 'ابدأ من القسيمة واكتب الصحيح بنفسك' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(screen.getByRole('radio', { name: /ابدأ من القسيمة/ })).toBeChecked();
  });


  it('calculates the month again, shows paid, right and difference, and the next run pays it', async () => {
    const api = setup();
    api.repair();
    const { user } = api.form();
    const table = within(await screen.findByRole('table', { name: 'البنود المتغيّرة' }));
    const row = within(table.getByRole('row', { name: /بدل الاتصال/ }));
    expect(row.getByText('0.00')).toBeInTheDocument();
    expect(row.getByText('300.00')).toBeInTheDocument();
    const result = within(screen.getByRole('region', { name: 'نتيجة التصحيح' }));
    expect(result.getByText('للموظف 300.00 ر.س.')).toBeInTheDocument();
    expect(result.getByText(/أول مسير شهر لاحق/)).toBeInTheDocument();
    expect(screen.getByText(/النظام لا يحوّل أي مبلغ/)).toBeInTheDocument();
    expect(screen.queryByLabelText(/موافقة الموظف/)).toBeNull();

    await user.click(screen.getByRole('button', { name: SAVE }));
    expect(screen.getByText('اكتب السبب في 10 إلى 500 حرف.')).toBeInTheDocument();
    await typeReason(user);
    await user.click(screen.getByRole('button', { name: SAVE }));
    await waitFor(() => expect(window.location.pathname).toBe(PAYROLL_PATHS.payslip(api.locked.id, api.person.id)));
    expect(api.db.fixes).toHaveLength(1);
    expect(api.slip.net_amount).toBe(api.db.payslips.get(api.locked.id)![0]!.net_amount);

    calculate(api.db, api.next);
    const line = api.db.payslips.get(api.next.id)!.find(({ employee_id }) => employee_id === api.person.id)!.lines.find(({ code }) => code === 'CORRECTION_ADDED');
    expect(line).toMatchObject({ amount: 30_000, correction: { month: api.locked.month } });
  });

  it('nothing moved: says so and offers nothing to save', async () => {
    const api = setup();
    api.form();
    expect(await screen.findByText(/القسيمة صحيحة حسب بيانات اليوم/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: SAVE })).toBeNull();
  });

  it('a changed line can be kept as it was paid', async () => {
    const api = setup();
    api.repair();
    const { user } = api.form();
    await user.click(await screen.findByRole('button', { name: 'أبقِه كما في القسيمة: بدل الاتصال' }));
    expect(await screen.findByText(/القسيمة صحيحة/)).toBeInTheDocument();
  });

  it('half a day is shown as it is, and is not typed over as a whole one (q1066-4)', async () => {
    const api = setup();
    api.slip.lines.push({ code: 'ABSENCE', kind: 'DEDUCTION', amount: 35_000, quantity: 3, quantity_x100: 350, unit: 'DAYS', rate_bp: null });
    const { user } = api.form();
    await user.click(await screen.findByRole('radio', { name: /ابدأ من القسيمة/ }));
    expect((await screen.findAllByText('3.5 يوم')).length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: /^اكتب الصحيح: خصم الغياب/ }));
    const field = within(await screen.findByRole('dialog')).getByLabelText(/الأيام الصحيحة/);
    expect(field).toHaveValue('');
    expect(field).toHaveAccessibleDescription(/المسجّل الآن 3\.5 يوم\. هنا تُكتب الأيام الكاملة فقط/);
  });

  it('on a phone every line is a card with its buttons', async () => {
    setWidth(false);
    const api = setup();
    api.repair();
    api.form();
    const cards = within(await screen.findByRole('list', { name: 'البنود المتغيّرة' }));
    expect(cards.getByRole('button', { name: 'أبقِه كما في القسيمة: بدل الاتصال' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('taking money back needs the date of the written consent', async () => {
    const api = setup();
    const { user } = api.form();
    await user.click(await screen.findByRole('radio', { name: /ابدأ من القسيمة/ }));
    await user.click(await screen.findByRole('button', { name: 'أضف بندًا ليس في القسيمة' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/البند/), 'WORK_DAYS_DEDUCTED');
    await user.type(dialog.getByLabelText(/الأيام الصحيحة/), '40');
    await user.click(dialog.getByRole('button', { name: 'احسب بهذه القيمة' }));
    expect(dialog.getByText('اكتب عدد أيام كاملًا لا يزيد على 31.')).toBeInTheDocument();
    await user.clear(dialog.getByLabelText(/الأيام الصحيحة/));
    await user.type(dialog.getByLabelText(/الأيام الصحيحة/), '٢');
    await user.click(dialog.getByRole('button', { name: 'احسب بهذه القيمة' }));

    expect(await screen.findByText(/^يُسترد من الموظف/)).toBeInTheDocument();
    expect(screen.getByText(/حد نصف الأجر/)).toBeInTheDocument();
    await typeReason(user);
    await user.click(screen.getByRole('button', { name: SAVE }));
    expect(screen.getByText('اكتب تاريخ الموافقة الكتابية.')).toBeInTheDocument();
    expect(api.db.fixes).toHaveLength(0);
    await user.type(screen.getByLabelText(/تاريخ موافقة الموظف/), '2026-12-01');
    await user.click(screen.getByRole('button', { name: SAVE }));
    await waitFor(() => expect(api.db.fixes).toHaveLength(1));
    expect(api.db.fixes[0]).toMatchObject({ consent_on: '2026-12-01' });
  });

  it('a payslip from the confirmed sheet: a changed day is settled there, and it says how many wait', async () => {
    const api = setup();
    api.slip.facts.attendance = {
      source: 'CONFIRMED_SHEET',
      sheets: [{ legal_entity_id: api.locked.legal_entity_id, version_id: '8b000000-0000-4000-8000-000000000001', version_no: 1 }],
      left_out: false,
      excused_days: 0,
      excused_minutes: 0,
      overtime_minutes: 0,
      overtime_waiting_minutes: 0,
      not_priced: [],
      differences: [],
    } as unknown as typeof api.slip.facts.attendance;
    api.db.sheetDifferences = new Map([[api.person.id, { waiting: 3, added: 1 }]]);
    const { user } = api.form();
    expect(await screen.findByText('في هذا الشهر 3 أيام تغيّر حضورها بعد التأكيد، وتنتظر قرارك في كشف الحضور.')).toBeInTheDocument();
    expect(screen.getByText(/أُضيف فرق يوم واحد إلى راتب من قبل/)).toBeInTheDocument();
    const link = screen.getByRole('link', { name: 'افتح كشف الحضور لهذا الشهر' });
    expect(link).toHaveAttribute('href', `/time/sheet?entity=${api.locked.legal_entity_id}&month=${api.locked.month}`);
    await user.click(screen.getByRole('button', { name: 'أضف بندًا ليس في القسيمة' }));
    const options = within(await screen.findByRole('dialog')).getAllByRole('option').map((option) => (option as HTMLOptionElement).value);
    expect(options).toContain('BONUS');
    for (const code of ['ABSENCE', 'UNPAID_LEAVE', 'OVERTIME', 'LATE']) expect(options).not.toContain(code);
  });

  it('moved since: nothing is saved, the new figures are shown and what was written stays', async () => {
    const api = setup();
    api.repair();
    const { user } = api.form();
    await screen.findByText('للموظف 300.00 ر.س.');
    api.db.components.at(-1)!.amount = 50_000;
    await typeReason(user);
    await user.click(screen.getByRole('button', { name: SAVE }));
    expect(await screen.findByText(/تغيّر شيء بعد عرض الأرقام/)).toBeInTheDocument();
    expect(await screen.findByText('للموظف 500.00 ر.س.')).toBeInTheDocument();
    expect(screen.getByLabelText(/سبب التصحيح/)).toHaveValue(REASON);
    expect(api.db.fixes).toHaveLength(0);
  });

  it('a lost answer: it looks whether the correction arrived instead of saving twice', async () => {
    let lost = true;
    const api = setup([
      http.post('*/v1/payroll/runs/:run/payslips/:employee/corrections', async ({ request }) => {
        if (!lost) return undefined;
        lost = false;
        await fetchInto(api, (await request.clone().json()) as Parameters<typeof payrollApi.createCorrection>[3]);
        return HttpResponse.error();
      }),
    ]);
    api.repair();
    const { user } = api.form();
    await screen.findByText('للموظف 300.00 ر.س.');
    await typeReason(user);
    await user.click(screen.getByRole('button', { name: SAVE }));
    await waitFor(() => expect(window.location.pathname).toBe(PAYROLL_PATHS.payslip(api.locked.id, api.person.id)));
    expect(api.db.fixes).toHaveLength(1);
  });

  it('his own payslip is corrected by somebody else; without a contract the other start is offered', async () => {
    const own = setup();
    own.db.myEmployeeId = own.person.id;
    const view = own.form();
    expect(await screen.findByText(/هذه قسيمتك/)).toBeInTheDocument();
    view.unmount();

    const none = setup();
    none.people.contracts.set(none.person.id, []);
    const { user } = none.form();
    await user.click(await screen.findByRole('button', { name: 'ابدأ من القسيمة واكتب الصحيح بنفسك' }));
    expect(await screen.findByRole('button', { name: 'أضف بندًا ليس في القسيمة' })).toBeInTheDocument();
    expect(screen.queryByText(/لا يوجد اليوم عقد/)).toBeNull();
  });
});

describe('a day of the month that a later run settled (T-0286)', () => {
  type Detail = { field: string; code: string };
  /** The preview is refused with these details while the draft has what they are about. */
  const refusing = (status: 400 | 409, details: Detail[], about: (draft: { start_from: string; keep?: string[]; lines?: Array<{ days?: number }> }) => boolean) =>
    setup([
      http.post('*/v1/payroll/runs/:run/payslips/:employee/corrections/preview', async ({ request }) => {
        const body = (await request.clone().json()) as { draft?: never } & Parameters<typeof about>[0];
        return about(body.draft ?? body) ? HttpResponse.json({ error: { code: status === 400 ? 'VALIDATION_FAILED' : 'CONFLICT', message: 'x', request_id: 'r', details } }, { status }) : undefined;
      }),
    ]);

  it.each([
    ['draft.start_from', 'DAY_IN_SENT_RUN', { field: 'sent_month:2026-12', code: 'APPROVED' }, /دخل فرقه في مسير ديسمبر 2026 \(حالته: معتمد\)/],
    ['status', 'DAY_PRICED', { field: 'priced_month:2026-12', code: 'CALCULATED' }, /ودخل في مسير ديسمبر 2026 \(حالته: محسوب\)/],
  ])('%s %s names the run and where it stands', async (field, code, run, text) => {
    refusing(409, [{ field, code }, run], () => true).form();
    const said = await screen.findByRole('alert');
    expect(said).toHaveTextContent(text);
    expect(said).not.toHaveTextContent(/[A-Z]{3}|\{\{/);
  });

  it('a day of it cannot be worked out again: starts from the payslip in place of it', async () => {
    const { user } = refusing(409, [{ field: 'draft.start_from', code: 'CHANGED_DAY_UNKNOWN' }], ({ start_from }) => start_from === 'DATA').form();
    await user.click(within(await screen.findByRole('alert')).getByRole('button', { name: 'ابدأ من القسيمة واكتب الصحيح بنفسك' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('what was refused can be taken out of the draft, and nothing else of it', () => {
    const failure = (code: string, field: string, ...more: Detail[]) => ({ kind: 'error' as const, code: 'CONFLICT', requestId: null, details: [{ field, code }, ...more] });
    const settled = { field: 'settled_month:2026-12', code: 'LOCKED' };
    const days = withTyped(withTyped(EMPTY_DRAFT, { code: 'WORK_DAYS_DEDUCTED', unit: 'DAYS', value: 2 }), { code: 'ABSENCE', unit: 'DAYS', value: 1 });
    const beside = failure('DAYS_BESIDE_SETTLED_DAY', 'draft.lines', settled);
    expect(runInTheWay(beside)).toEqual({ month: '2026-12', status: 'LOCKED' });
    // The other days are not the reason: they stay as they were typed.
    expect(withoutRefused(days, beside)?.typed.map(({ code }) => code)).toEqual(['ABSENCE']);
    expect(withoutRefused(EMPTY_DRAFT, beside)).toBeNull();
    const kept = withKept(withKept(EMPTY_DRAFT, 'LATE', true), 'ABSENCE', true);
    expect(withoutRefused(kept, failure('MOVES_WITH_DAYS_BY_HAND', 'draft.keep[1]'))?.keep).toEqual(['LATE']);
    expect(withoutRefused(kept, failure('TOO_MANY', 'draft.keep'))).toBeNull();
    expect(runInTheWay(failure('TOO_MANY', 'draft.keep'))).toBeNull();
  });
});

/** Stores it as the server would, behind the lost answer. */
async function fetchInto(api: ReturnType<typeof setup>, input: Parameters<typeof payrollApi.createCorrection>[3]) {
  await payrollApi.createCorrection(api.client, api.locked.id, api.person.id, input);
}

describe('the corrections of a payslip', () => {
  it('stand under the locked payslip, with the paper; a mistake is taken back', async () => {
    const api = setup();
    const one = await api.saved();
    const { user } = renderScreen(<PayslipPage runId={api.locked.id} employeeId={api.person.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByRole('link', { name: 'سجّل تصحيحًا آخر' })).toHaveAttribute('href', PAYROLL_PATHS.correct(api.locked.id, api.person.id));
    const card = within(screen.getByRole('article', { name: /^تصحيح 1/ }));
    expect(card.getByText('ينتظر')).toBeInTheDocument();
    expect(card.getByText('للموظف 100.00 ر.س.')).toBeInTheDocument();
    expect(card.getByRole('button', { name: 'ورقة التصحيح (PDF)' })).toBeInTheDocument();
    expect(card.queryByRole('button', { name: 'سُوّي في المخالصة النهائية' })).toBeNull();

    await user.click(card.getByRole('button', { name: 'إلغاء التصحيح' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، ألغِ التصحيح' }));
    expect(await screen.findByText('أُلغي التصحيح.')).toBeInTheDocument();
    expect(one.cancel_reason).toBe('MISTAKE');
    expect(await screen.findByText('ملغى')).toBeInTheDocument();
  });

  it('who may only read sees them without buttons; an open run has no such part', async () => {
    const api = setup();
    await api.saved();
    const reader = renderScreen(<PayslipPage runId={api.locked.id} employeeId={api.person.id} />, { client: api.client, permissions: READER });
    expect(await screen.findByText('للموظف 100.00 ر.س.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إلغاء التصحيح' })).toBeNull();
    expect(screen.queryByRole('link', { name: 'سجّل تصحيحًا آخر' })).toBeNull();
    reader.unmount();

    calculate(api.db, api.next);
    renderScreen(<PayslipPage runId={api.next.id} employeeId={api.person.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(`فرق تصحيح قسيمة ${api.locked.month}`)).toBeInTheDocument();
    expect(screen.queryByText('تصحيح هذه القسيمة')).toBeNull();
    expect(screen.getByRole('button', { name: 'ورقة التصحيح (PDF)' })).toBeInTheDocument();
  });

  it('somebody who left: the words of the card, and closing it as settled in his final settlement', async () => {
    const api = setup();
    const one = await api.saved();
    api.person.status = 'INACTIVE';
    const { user } = renderScreen(<CorrectionsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/فقد يُصرف مرة ثانية إذا عاد الموظف/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'تنتظرك: انتهت خدمته (1)' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'سُوّي في المخالصة النهائية' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText('هل أدخلت 100.00 ر.س في المخالصة النهائية؟ بعد التسجيل لن يصرفه أو يخصمه أي مسير.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'نعم، أدخلته في المخالصة' }));
    expect(await screen.findByText('لا فروقات مفتوحة')).toBeInTheDocument();
    expect(one.cancel_reason).toBe('FINAL_SETTLEMENT');
  });

  it('a run took it meanwhile and was locked: plain words, and the list is read again', async () => {
    const api = setup();
    await api.saved();
    const { user } = renderScreen(<CorrectionsPage />, { client: api.client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'إلغاء التصحيح' }));
    calculate(api.db, api.next);
    api.next.status = 'LOCKED';
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'نعم، ألغِ التصحيح' }));
    expect(await dialog.findByText(/دخل هذا التصحيح في مسير/)).toBeInTheDocument();
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(await screen.findByText('لا فروقات مفتوحة')).toBeInTheDocument();
  });
});

describe('rules of a correction', () => {
  const data = { start: 'DATA' as const, fromSheet: false };
  it('what HR types for a line, and in what', () => {
    expect(unitOf('ABSENCE', data)).toBe('DAYS');
    expect(unitOf('OVERTIME', data)).toBe('MINUTES');
    expect(unitOf('OVERTIME', { ...data, start: 'PAID' })).toBeNull();
    expect(unitOf('LATE', data)).toBe('AMOUNT');
    expect(unitOf('NAME_7F', data)).toBe('AMOUNT');
    for (const code of ['BASIC', 'GOSI_EMPLOYEE', 'SICK_LEAVE_REDUCED', 'LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', 'CORRECTION_ADDED']) expect(unitOf(code, data)).toBeNull();
    expect(addable([{ code: 'BONUS' }], data)).not.toContain('BONUS');
  });

  it('reads zero, days, hours and riyals', () => {
    expect(['0', '0:00', '0.00', '٠'].map((text) => parseValue('AMOUNT', text))).toEqual([0, 0, 0, 0]);
    expect([parseValue('DAYS', '31'), parseValue('DAYS', '32'), parseValue('DAYS', '1.5')]).toEqual([31, null, null]);
    expect([parseValue('MINUTES', '2:30'), parseValue('MINUTES', '2.5')]).toEqual([150, null]);
    expect([parseValue('AMOUNT', '250.5'), parseValue('AMOUNT', '-5'), parseValue('AMOUNT', '')]).toEqual([25_050, null, null]);
  });

  it('a typed line is no kept line, and another start drops what cannot be typed from there', () => {
    const kept = withKept(EMPTY_DRAFT, 'LATE', true);
    const typed = withTyped(withTyped(kept, { code: 'LATE', unit: 'AMOUNT', value: 5 }), { code: 'OVERTIME', unit: 'MINUTES', value: 60 });
    expect(typed.keep).toEqual([]);
    expect(withStart(typed, 'PAID').typed.map(({ code }) => code)).toEqual(['LATE']);
  });

  it('closing by hand, as the server decides it', () => {
    const one = { run_id: 'r', employee: { id: 'e' }, seq: 1, settlements: [], waits_for: 'NEXT_RUN', still_owed: 5, cancelled_at: null, cancel_reason: null } as unknown as PayslipCorrection;
    const inRun = (run_status: string) => ({ ...one, waits_for: 'FINAL_SETTLEMENT', settlements: [{ run_status }] }) as unknown as PayslipCorrection;
    expect(waysToClose(one, [one])).toEqual({ mistake: true, settled: false });
    expect(waysToClose(one, [one, { ...one, seq: 2 }])).toEqual({ mistake: false, settled: false });
    expect(waysToClose(one, [one, { ...one, seq: 2, cancel_reason: 'MISTAKE' }]).mistake).toBe(true);
    expect(waysToClose(inRun('LOCKED'), [])).toEqual({ mistake: false, settled: true });
    expect(waysToClose(inRun('REVIEWED'), [])).toEqual({ mistake: false, settled: false });
    expect(waysToClose({ ...one, cancelled_at: 'x' }, [])).toEqual({ mistake: false, settled: false });
  });

  it('reads the address of the form', () => {
    const [run, employee] = ['90000000-0000-4000-8000-000000000001', '90000000-0000-4000-8000-000000000002'];
    expect(readCorrectPath(PAYROLL_PATHS.correct(run, employee))).toEqual({ runId: run, employeeId: employee });
    expect(readCorrectPath(PAYROLL_PATHS.payslip(run, employee))).toBeNull();
  });
});
