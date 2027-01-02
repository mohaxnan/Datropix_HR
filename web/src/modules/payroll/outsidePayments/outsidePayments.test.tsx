import { addDays, todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler, getResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { recordByColleague } from '@/mocks/outsidePaymentsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { keptLocked } from '@/mocks/payrollReopenHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import { formatSar } from '../payrollModel';
import { earliestDay, recordErrors, recordInput, refusedItems, serverErrors, takeBackProblem, wholeRefusalOf } from './outsidePaymentsModel';

// What a locked run leaves to be paid by hand, and the record that it was paid (T-0280 S3m-4).
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunPayOutside]);
const RECORD = '*/v1/payroll/runs/:id/outside-payments/record';
const TRIP = { code: 'ADD_READY_BUSINESS_TRIP', name_ar: 'رحلة عمل', name_en: 'Business trip' };
/** He got more overtime by hand than is right now. */
const OVER = { code: 'ATTENDANCE_DIFFERENCE_2026_11', name_ar: 'فرق العمل الإضافي نوفمبر 2026', name_en: 'Overtime difference, November 2026' };
const CLAIM = { code: 'ADD_READY_EXPENSE_CLAIM', name_ar: 'مطالبة مالية', name_en: 'Expense claim' };

/** The last month is locked. Outside it: a trip of the first four, the reader among them, and two claims of the second. */
function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.status === 'LOCKED')!;
  const slips = db.payslips.get(run.id)!;
  slips.slice(0, 4).forEach((slip, n) => (slip.facts.outside_run = [{ ...TRIP, amount: (n + 1) * 100_00 }]));
  slips[1]!.facts.outside_run!.push({ ...CLAIM, amount: 30_00 }, { ...CLAIM, amount: 20_00 });
  slips[3]!.facts.outside_run = [{ ...OVER, amount: -5_00 }];
  const nameOf = (n: number) => people.employees.find((one) => one.id === slips[n]!.employee_id)!.full_name_ar;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { db, run, slips, nameOf, client };
}
type Api = ReturnType<typeof setup>;
function open(api: Api, path = PAYROLL_PATHS.outsidePayments(api.run.id), permissions = HR) {
  window.history.replaceState(null, '', path);
  return renderScreen(<PayrollRoutePage />, { client: api.client, permissions });
}
const box = (api: Api, n: number, item = TRIP.name_ar) => screen.findByRole('checkbox', { name: `اختر ${item}: ${api.nameOf(n)}` });
const dialog = () => within(screen.getByRole('dialog'));
const tab = (name: RegExp) => within(screen.getByRole('group', { name: 'حالة الدفع' })).getByRole('button', { name });
const bar = () => within(screen.getByRole('region', { name: 'المبالغ المختارة' }));
const save = (halalas: number, word = 'سجّل دفع') => dialog().getByRole('button', { name: `${word} ${formatSar(halalas)}` });

beforeEach(() => {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('recording what was paid by hand', () => {
  it('two amounts at once: one line per person and item, nothing is called paid before, and nobody records his own', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await box(api, 1));
    // Two claims of one person are one amount.
    await user.click(await box(api, 1, CLAIM.name_ar));
    expect(tab(/^لم يُسجَّل دفعها/)).toHaveTextContent('(4)');
    expect(tab(/^مدفوعة/)).toHaveTextContent('(0)');
    expect(tab(/^لا مبلغ لدفعها/)).toHaveTextContent('(1)');
    expect(screen.queryByRole('checkbox', { name: `اختر رحلة عمل: ${api.nameOf(0)}` })).toBeNull();
    expect(screen.getByText('هذا مبلغك. يسجّل دفعه شخص آخر.')).toBeInTheDocument();

    await user.click(bar().getByRole('button', { name: 'سجّل الدفع' }));
    expect(dialog().getByText(/لا يحوّل النظام أي مبلغ/)).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^رقم الحوالة أو الإيصال/), ' R-7 ');
    await user.click(save(250_00));
    expect(await screen.findByText('سُجّل الدفع. عدد المبالغ: 2. الباقي دون تسجيل: 2.')).toBeInTheDocument();
    expect(api.db.outside.sent[0]).toMatchObject({
      paid_on: todayCivilDate(),
      reference: 'R-7',
      items: [
        { employee_id: api.slips[1]!.employee_id, code: TRIP.code, expected_amount: 200_00 },
        { employee_id: api.slips[1]!.employee_id, code: CLAIM.code, expected_amount: 50_00 },
      ],
    });
    await user.click(tab(/^مدفوعة/));
    expect(screen.getAllByText('R-7')).toHaveLength(2);
  });

  it('an answer that never came is sent again with the same key, and is stored once', async () => {
    // The server stores it, and the answer gets lost on the way.
    let lost = true;
    const api: Api = setup([
      http.post(RECORD, async ({ request }) => {
        if (!lost) return undefined;
        lost = false;
        await getResponse(createPayrollHandlers(api.db), request);
        return HttpResponse.error();
      }),
    ]);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: `سجّل الدفع ${api.nameOf(2)}: رحلة عمل` }));
    await user.click(save(300_00));
    expect(await dialog().findByText(/ولا نعرف هل حُفظ التسجيل/)).toBeInTheDocument();
    await user.click(save(300_00));
    await screen.findByText(/^سُجّل الدفع\. عدد المبالغ: 1/);
    const [first, second] = api.db.outside.sent;
    expect(second!.idempotency_key).toBe(first!.idempotency_key);
    expect(api.db.outside.records).toHaveLength(1);
  });

  it('a colleague was faster with one of two: nothing is saved, he is named, and the rest can be sent', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await box(api, 1));
    await user.click(await box(api, 2));
    recordByColleague(api.db, api.run, api.slips[1]!.employee_id, TRIP.code, 200_00, todayCivilDate());
    await user.click(bar().getByRole('button', { name: 'سجّل الدفع' }));
    await user.click(save(500_00));
    expect(await dialog().findByText(new RegExp(`${api.nameOf(1)}: رحلة عمل: سُجّل دفعه في .* سجّله زميل الرواتب`))).toBeInTheDocument();
    expect(api.db.outside.records).toHaveLength(1);
    await user.click(save(300_00, 'سجّل الباقي:'));
    await waitFor(() => expect(api.db.outside.records).toHaveLength(2));
  });

  it('an amount that changed is said with what it is now, and then saved as it is', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: `سجّل الدفع ${api.nameOf(2)}: رحلة عمل` }));
    api.slips[2]!.facts.outside_run![0]!.amount = 310_00;
    await user.click(save(300_00));
    expect(await dialog().findByText(/تغيّر بعد أن فتحت الصفحة\. هو الآن 310\.00 ر\.س/)).toBeInTheDocument();
    await user.click(save(310_00, 'سجّل الباقي:'));
    await waitFor(() => expect(api.db.outside.records[0]?.payment.amount).toBe(310_00));
  });

  it('a day that is not allowed stays at its field', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: `سجّل الدفع ${api.nameOf(2)}: رحلة عمل` }));
    const day = dialog().getByLabelText(/^تاريخ الدفع/);
    await user.clear(day);
    await user.click(save(300_00));
    expect(day).toBeInvalid();
    expect(api.db.outside.sent).toHaveLength(0);
  });

  it('taking a record back needs a reason; the amount is due again and the record stays in sight', async () => {
    const api = setup();
    recordByColleague(api.db, api.run, api.slips[2]!.employee_id, TRIP.code, 300_00, todayCivilDate());
    expect(keptLocked(api.db, api.run)).toBe('RUN_PAID_BY_HAND');
    const { user } = open(api);
    await box(api, 1);
    await user.click(tab(/^مدفوعة/));
    await user.click(screen.getByRole('button', { name: `ألغِ التسجيل ${api.nameOf(2)}: رحلة عمل` }));
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), 'خطأ');
    await user.click(dialog().getByRole('button', { name: 'ألغِ التسجيل' }));
    expect(dialog().getByText('اكتب السبب في 10 أحرف على الأقل.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), ' في اختيار الموظف');
    await user.click(dialog().getByRole('button', { name: 'ألغِ التسجيل' }));
    await screen.findByText(/^أُلغي التسجيل\. عدد المبالغ: 1/);
    await user.click(tab(/^لم يُسجَّل دفعها/));
    expect(screen.getByText('تسجيلات أُلغيت (1)')).toBeInTheDocument();
    expect(screen.getByText(/خطأ في اختيار الموظف/)).toBeInTheDocument();
    expect(keptLocked(api.db, api.run)).not.toBe('RUN_PAID_BY_HAND');
  });
});

describe('when the list changed meanwhile', () => {
  const down = () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });
  const LIST = '*/v1/payroll/runs/:id/outside-payments';

  it.each([
    ['already paid', /: سُجّل دفعه من قبل\.$/, (api: Api) => void recordByColleague(api.db, api.run, api.slips[2]!.employee_id, TRIP.code, 300_00, todayCivilDate())],
    ['another amount', /: تغيّر بعد أن فتحت الصفحة\.$/, (api: Api) => void (api.slips[2]!.facts.outside_run![0]!.amount = 310_00)],
  ])('refused (%s) and not to be read again: nothing of before is said or offered, and the page is read anew (s3m4-2)', async (_, text, change) => {
    let broken = false;
    const api = setup([http.get(LIST, () => (broken ? down() : undefined))]);
    const { user } = open(api);
    await user.click(await box(api, 1));
    await user.click(await box(api, 2));
    change(api);
    broken = true;
    await user.click(bar().getByRole('button', { name: 'سجّل الدفع' }));
    await user.click(save(500_00));
    expect(await dialog().findByText(text)).toHaveTextContent(api.nameOf(2));
    expect(dialog().getByText(/^لم يُحفظ شيء، وتعذّرت قراءة القائمة/)).toBeInTheDocument();
    expect(dialog().queryByText(/وحالته/)).toBeNull();
    expect(dialog().queryByRole('button', { name: /^سجّل/ })).toBeNull();
    expect(api.db.outside.sent).toHaveLength(1);
    await user.click(dialog().getAllByRole('button', { name: /إلغاء|إغلاق/ })[0]!);
    // The old list would offer the amounts again.
    await waitFor(() => expect(screen.queryByRole('checkbox')).toBeNull());
    broken = false;
    await user.click(await screen.findByRole('button', { name: /حاول|أعد/ }));
    expect(await box(api, 1)).not.toBeChecked();
  });

  it('a chosen amount that a colleague recorded is out of the choice: the bar never undoes his record (s3m4-3)', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await box(api, 1));
    await user.click(await box(api, 2));
    recordByColleague(api.db, api.run, api.slips[1]!.employee_id, TRIP.code, 200_00, todayCivilDate());
    await user.click(bar().getByRole('button', { name: 'سجّل الدفع' }));
    await user.click(save(500_00));
    await dialog().findByText(/سجّله زميل الرواتب/);
    await user.click(dialog().getAllByRole('button', { name: /إلغاء|إغلاق/ })[0]!);
    expect(await screen.findByRole('region', { name: 'المبالغ المختارة' })).toHaveTextContent(/مبلغ واحد · 300\.00/);
    expect(bar().queryByRole('button', { name: 'ألغِ التسجيل' })).toBeNull();
  });

  it('stored at first, taken back by a colleague, and sent again: it is not called recorded (s3m4-4)', async () => {
    let lost = true;
    const api: Api = setup([
      http.post(RECORD, async ({ request }) => {
        if (!lost) return undefined;
        lost = false;
        await getResponse(createPayrollHandlers(api.db), request);
        const record = api.db.outside.records.find(({ employeeId }) => employeeId === api.slips[2]!.employee_id)!;
        record.payment = { ...record.payment, taken_back: { at: new Date().toISOString(), by_membership_id: 'x', by: null, reason: 'سُجّل بالخطأ' } };
        return HttpResponse.error();
      }),
    ]);
    const { user } = open(api);
    await user.click(await box(api, 1));
    await user.click(await box(api, 2));
    await user.click(bar().getByRole('button', { name: 'سجّل الدفع' }));
    await user.click(save(500_00));
    await dialog().findByText(/ولا نعرف هل حُفظ التسجيل/);
    await user.click(save(500_00));
    expect(await screen.findByText(/^عدد المبالغ غير المسجلة كمدفوعة الآن: 1 من 2/)).toBeInTheDocument();
    expect(screen.queryByText(/^سُجّل الدفع\./)).toBeNull();
  });
});

describe('an amount below zero (q1047-7)', () => {
  it('is nothing to pay: said, without a button, and in no total', async () => {
    const api = setup();
    const { user } = open(api);
    await box(api, 1);
    await user.click(tab(/^الكل/));
    const line = screen.getByText(/^لا شيء يُدفع هنا: ما حُسب له يدويًا من قبل زاد على المستحق/).closest('tr')!;
    expect(line).toHaveTextContent(OVER.name_ar);
    expect(line).toHaveTextContent('لا مبلغ لدفعه');
    expect(within(line).queryByRole('button')).toBeNull();
    expect(within(line).queryByRole('checkbox')).toBeNull();
    // 100 + 200 + 50 + 300, and not 5 less.
    expect(screen.getByRole('row', { name: /^مجموع المعروض/ })).toHaveTextContent('650.00');
    await user.click(tab(/^لا مبلغ لدفعها/));
    expect(screen.queryByRole('row', { name: /^مجموع المعروض/ })).toBeNull();
  });

  it('alone in the run: nobody waits, and nothing is called recorded', async () => {
    const api = setup();
    api.slips.slice(0, 3).forEach((slip) => delete slip.facts.outside_run);
    open(api);
    expect(await screen.findByText('لا مبالغ بانتظار الدفع')).toBeInTheDocument();
    expect(screen.queryByText('سُجّل دفع كل المبالغ')).toBeNull();
  });
});

describe('who sees what', () => {
  it('without the right it is only read', async () => {
    const api = setup();
    api.db.outside.allowed = false;
    open(api, undefined, grantedPermissions(READ));
    expect(await screen.findByText(/^للاطلاع فقط/)).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: /سجّل الدفع/ })).toBeNull();
  });

  it('a run that is not locked records nothing; one with nothing outside it says so', async () => {
    const api = setup();
    const draft = api.db.runs.find((one) => one.status !== 'LOCKED')!;
    const view = open(api, PAYROLL_PATHS.outsidePayments(draft.id));
    expect(await screen.findByText(/^لا يُسجَّل دفع ما هو خارج المسير قبل قفله/)).toBeInTheDocument();
    view.unmount();
    for (const slip of api.slips) delete slip.facts.outside_run;
    open(api);
    expect(await screen.findByText('لا مبالغ خارج هذا المسير')).toBeInTheDocument();
  });

  it('the salaries page leads here with both sums, also in a month whose salaries nobody followed', async () => {
    const api = setup();
    recordByColleague(api.db, api.run, api.slips[2]!.employee_id, TRIP.code, 300_00, todayCivilDate());
    open(api, PAYROLL_PATHS.payments(api.run.id));
    const link = await screen.findByRole('link', { name: 'سجل ما يُصرف يدويًا' });
    expect(link).toHaveAttribute('href', PAYROLL_PATHS.outsidePayments(api.run.id));
    const line = link.closest<HTMLElement>('[data-by-hand-line]')!;
    expect(line).toHaveTextContent(/لم يُسجَّل دفعها:.*350\.00.*مدفوعة:.*300\.00/);
  });

  it('the payslip of a locked run says what was paid, and that it could not be read', async () => {
    const api = setup();
    recordByColleague(api.db, api.run, api.slips[1]!.employee_id, TRIP.code, 200_00, todayCivilDate());
    const view = open(api, PAYROLL_PATHS.payslip(api.run.id, api.slips[1]!.employee_id));
    await waitFor(() => expect(document.querySelector('[data-person-by-hand]')).toHaveTextContent(/رحلة عمل مدفوع.*مطالبة مالية لم يُسجَّل دفعه/));
    view.unmount();
    const down = setup([http.get('*/v1/payroll/runs/:id/outside-payments', () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }))]);
    open(down, PAYROLL_PATHS.payslip(down.run.id, down.slips[1]!.employee_id));
    expect(await screen.findByText('لم نتمكن من معرفة ما دُفع منها.')).toBeInTheDocument();
  });

  it('a right that was taken meanwhile is said in the form', async () => {
    const api = setup([http.post(RECORD, () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))]);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: `سجّل الدفع ${api.nameOf(2)}: رحلة عمل` }));
    await user.click(save(300_00));
    expect(await dialog().findByText(/ليست لديك صلاحية تسجيل ما يُصرف خارج المسير/)).toBeInTheDocument();
  });
});

describe('the rules of the form', () => {
  it('the day, the number and the reason as the server judges them', () => {
    const today = '2027-01-02';
    expect(earliestDay('2026-12')).toBe(addDays('2026-12-01', -366));
    expect(recordErrors({ paid_on: '2027-01-03', reference: '' }, today, '2026-12')).toEqual({ paid_on: 'byHand.error.FUTURE_DATE' });
    expect(recordErrors({ paid_on: '2025-11-29', reference: 'x'.repeat(61) }, today, '2026-12')).toEqual({ paid_on: 'byHand.error.TOO_EARLY', reference: 'form.tooLong' });
    expect(recordErrors({ paid_on: earliestDay('2026-12'), reference: ' ' }, today, '2026-12')).toEqual({});
    expect(recordInput([], { paid_on: today, reference: ' ' }, 'k').reference).toBeNull();
    expect(takeBackProblem('  123456789 ')).toBe('byHand.error.reasonShort');
    expect(takeBackProblem('1234567890')).toBeUndefined();
    expect(takeBackProblem('x'.repeat(301))).toBe('form.tooLong');
  });

  it('a refusal is put where it belongs', () => {
    const sent = [{ employee: { employee_id: 'a' }, code: 'X' }, { employee: { employee_id: 'b' }, code: 'X' }] as never;
    expect([...refusedItems([{ field: 'items[1]', code: 'STALE' }], sent)]).toEqual([['b:X', 'STALE']]);
    expect([...refusedItems([{ field: 'payment_ids[0]', code: 'STALE' }], sent)]).toEqual([['a:X', 'STALE']]);
    expect(wholeRefusalOf([{ field: 'idempotency_key', code: 'KEY_REUSED' }])).toBe('byHand.refused.KEY_REUSED');
    expect(wholeRefusalOf([{ field: 'paid_on', code: 'TOO_EARLY' }])).toBeNull();
    expect(serverErrors([{ field: 'paid_on', code: 'TOO_EARLY' }, { field: 'reason', code: 'LENGTH' }])).toEqual({ paid_on: 'byHand.error.TOO_EARLY', reason: 'byHand.error.reasonShort' });
  });
});
