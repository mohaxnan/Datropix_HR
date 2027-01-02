import { approvalsResources } from '@datropix/i18n/approvals';
import { disciplineResources } from '@datropix/i18n/discipline';
import { eosResources } from '@datropix/i18n/eos';
import { lettersResources } from '@datropix/i18n/letters';
import { loansResources } from '@datropix/i18n/loans';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type ApprovalsDb, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { asApiObject } from './approvalsTypes';
import { InboxPage } from './InboxPage';
import { RequestDetailPage } from './RequestDetailPage';
import { FACT_LABELS, readFacts } from './requestFacts';

vi.setConfig({ testTimeout: 20_000 });

const ENTITY_REF = '77777777-7777-4777-8777-777777777777';

/** What the services send with `submit_in`, per built-in request type, and how the page must say it (Arabic). */
const BUILT_IN: Array<{ code: string; facts: Record<string, unknown>; shown: Array<[label: string, value: string]>; line: string | null }> = [
  {
    code: 'letter',
    facts: { letter_type: 'SALARY_TRANSFER', language: 'AR' },
    shown: [
      ['نوع الخطاب', lettersResources.ar.type.SALARY_TRANSFER],
      ['لغة الخطاب', lettersResources.ar.language.AR],
    ],
    line: lettersResources.ar.type.SALARY_TRANSFER,
  },
  {
    code: 'loan',
    facts: { kind: 'LOAN', principal: 1_200_000, installment_count: 6, monthly_amount: 200_000, first_month: '2027-01', installment_share_bp: 3333, warnings: 'PROBATION,MAX_AMOUNT' },
    shown: [
      ['نوع السلفة', loansResources.ar.kind.LOAN],
      ['مبلغ السلفة', '12,000.00 ر.س'],
      ['عدد الأقساط', '6'],
      ['القسط الشهري، أكبر قسط', '2,000.00 ر.س'],
      ['أول شهر للخصم', 'يناير 2027'],
      ['أكبر قسط من الأجر الشهري', '33.33%'],
      ['للمراجعة قبل الاعتماد', 'الموظف في فترة التجربة، المبلغ أعلى من الحد الأعلى'],
    ],
    line: '12,000.00 ر.س · عدد الأقساط 6',
  },
  {
    code: 'loan_change',
    facts: { kind: 'POSTPONE', loan_id: ENTITY_REF },
    shown: [['التغيير المطلوب', 'تأجيل أقساط']],
    line: 'تأجيل أقساط',
  },
  // Since T-0193 the request says what is asked.
  {
    code: 'loan_change',
    facts: { kind: 'POSTPONE', loan_id: ENTITY_REF, months: '2027-03,2027-04', postponed_amount: 400_000 },
    shown: [
      ['الأشهر المطلوب تأجيلها', 'مارس 2027، أبريل 2027'],
      ['مجموع الأقساط المؤجلة', '4,000.00 ر.س'],
    ],
    line: 'تأجيل أقساط · 4,000.00 ر.س',
  },
  {
    code: 'loan_change',
    facts: { kind: 'RESCHEDULE', loan_id: ENTITY_REF, from_month: '2027-03', last_month: '2027-08', installment_count: 6, monthly_amount: 100_000 },
    shown: [
      ['أول شهر في الخطة الجديدة', 'مارس 2027'],
      ['آخر شهر في الخطة الجديدة', 'أغسطس 2027'],
      ['عدد الأقساط', '6'],
      ['القسط الشهري الجديد', '1,000.00 ر.س'],
    ],
    line: 'إعادة جدولة الأقساط · عدد الأقساط 6',
  },
  {
    code: 'loan_change',
    facts: { kind: 'SETTLE', loan_id: ENTITY_REF, settle_amount: 250_000, effect: 'SMALLER_INSTALLMENTS', intended_on: '2027-03-10' },
    shown: [
      ['مبلغ السداد المبكر', '2,500.00 ر.س'],
      ['أثر السداد', loansResources.ar.settle.effect.SMALLER_INSTALLMENTS],
      ['اليوم الذي ينوي السداد فيه', '10 مارس 2027'],
    ],
    line: 'سداد مبكر · 2,500.00 ر.س',
  },
  {
    code: 'custody_request',
    facts: { kind: 'ISSUE', category: 'LAPTOP' },
    shown: [
      ['الطلب', 'طلب عهدة'],
      ['الفئة', 'حاسب محمول'],
    ],
    line: 'حاسب محمول',
  },
  {
    code: 'discipline_penalty',
    facts: { violation_code: 'late_over_60', occurrence: 2, penalty_kind: 'DEDUCTION', deduction_amount: 25_050 },
    shown: [
      ['المخالفة', 'لا يمكن عرض الاسم هنا. اسأل مقدّم الطلب.'],
      ['درجة الجزاء في اللائحة', 'الثانية'],
      ['الجزاء', disciplineResources.ar.penaltyKind.DEDUCTION],
      ['مبلغ الحسم', '250.50 ر.س'],
    ],
    line: `${disciplineResources.ar.penaltyKind.DEDUCTION} · 250.50 ر.س`,
  },
  {
    code: 'eos_settlement',
    facts: { termination_type: 'RESIGNATION', service_days: 2190, net_amount: 4_500_000 },
    shown: [
      ['سبب انتهاء الخدمة', eosResources.ar.type.RESIGNATION],
      ['مدة الخدمة بالأيام', '2190'],
      ['صافي المستحقات', '45,000.00 ر.س'],
    ],
    line: `${eosResources.ar.type.RESIGNATION} · صافي المستحقات 45,000.00 ر.س`,
  },
  // Amounts set by hand (T-0290): less than the calculated amount is said first, in the line too.
  {
    code: 'eos_settlement',
    facts: { service_days: 2190, net_amount: 4_500_000, termination_type: 'ART_77_UNLAWFUL', award_edited: 4_000_000, award_calculated: 4_250_000, award_below_calculated: 250_000, leave_calculated: 90_000, leave_edited: 100_000, settlement_additions: 500_000, settlement_deductions: 70_000 },
    shown: [
      ['المكافأة أقل من المبلغ المحسوب بمقدار', '2,500.00 ر.س'],
      ['سبب انتهاء الخدمة', eosResources.ar.type.ART_77_UNLAWFUL],
      ['المكافأة كما حُسبت', '42,500.00 ر.س'],
      ['المكافأة المعدّلة يدويًا، وهي التي تُصرف', '40,000.00 ر.س'],
      ['بدل رصيد الإجازات المعدّل يدويًا، وهو الذي يُصرف', '1,000.00 ر.س'],
      ['إضافات أُدخلت يدويًا', '5,000.00 ر.س'],
      ['خصومات أُدخلت يدويًا', '700.00 ر.س'],
    ],
    line: `المكافأة أقل من المبلغ المحسوب بمقدار 2,500.00 ر.س · ${eosResources.ar.type.ART_77_UNLAWFUL} · صافي المستحقات 45,000.00 ر.س`,
  },
  // Additions below what was decided for earlier months come first (T-0280 S7).
  {
    code: 'eos_settlement',
    facts: { net_amount: 4_500_000, earlier_months_paid_outside: 1, earlier_months_in_settlement: 2, earlier_months_paid_less: 30_000 },
    shown: [
      ['إضافات الأشهر السابقة أقل من المبلغ الذي تقرر صرفه بمقدار', '300.00 ر.س'],
      ['عدد الأشهر السابقة التي تُصرف بإضافة في المخالصة', '2'],
      ['عدد الأشهر السابقة التي صُرفت بطريقة أخرى أو لا شيء مستحق فيها', '1'],
    ],
    line: 'إضافات الأشهر السابقة أقل من المبلغ الذي تقرر صرفه بمقدار 300.00 ر.س · صافي المستحقات 45,000.00 ر.س',
  },
  // Changed attendance days of closed months (T-0290): what he does not get comes first.
  {
    code: 'eos_settlement',
    facts: { net_amount: 4_500_000, attendance_to_pay: 12_300, attendance_to_take: 4_500, attendance_days_left_out: 2, attendance_left_out_to_pay: 1_000, attendance_left_out_to_take: 2_000 },
    shown: [
      ['فروقات حضور لصالح الموظف تُركت خارج المخالصة', '10.00 ر.س'],
      ['فروقات حضور من أشهر مقفلة تُصرف في المخالصة', '123.00 ر.س'],
      ['فروقات حضور من أشهر مقفلة تُخصم في المخالصة', '45.00 ر.س'],
      ['عدد أيام فروقات الحضور التي تُركت خارج المخالصة بسبب مكتوب', '2'],
      ['فروقات حضور على الموظف تُركت خارج المخالصة', '20.00 ر.س'],
    ],
    line: 'فروقات حضور لصالح الموظف تُركت خارج المخالصة 10.00 ر.س · صافي المستحقات 45,000.00 ر.س',
  },
  // The salary up to the last working day (T-0290 S-F1): a month that is not in it comes first.
  {
    code: 'eos_settlement',
    facts: { net_amount: 4_500_000, salary_to_pay: 385_000, salary_to_take: 1_500, salary_months_left_out: 1, salary_months_skipped: 2 },
    shown: [
      ['عدد أشهر الراتب التي تُركت خارج المخالصة بسبب مكتوب', '1'],
      ['عدد أشهر الراتب المتخطّاة التي لا تصرفها المخالصة ولم يُقرَّر فيها شيء', '2'],
      ['الراتب حتى آخر يوم عمل، يُصرف في المخالصة', '3,850.00 ر.س'],
      ['ما زاد من خصومات آخر راتب عليه، ويُخصم في المخالصة', '15.00 ر.س'],
    ],
    line: 'عدد أشهر الراتب التي تُركت خارج المخالصة بسبب مكتوب 1 · عدد أشهر الراتب المتخطّاة التي لا تصرفها المخالصة ولم يُقرَّر فيها شيء 2 · صافي المستحقات 45,000.00 ر.س',
  },
  // The attendance sheet was dismissed (T-0326).
  {
    code: 'eos_settlement',
    facts: { net_amount: 4_500_000, sheet_days_left_out: 3, sheet_overtime_unpaid_minutes: 90 },
    shown: [
      ['عدد أيام كشف الحضور التي تُركت خارج المخالصة، لا إضافة ولا خصمًا', '3'],
      ['دقائق عمل إضافي مسجّلة لا تحتسبها المخالصة', 'ساعة واحدة و30 دقيقة'],
    ],
    line: 'عدد أيام كشف الحضور التي تُركت خارج المخالصة، لا إضافة ولا خصمًا 3 · دقائق عمل إضافي مسجّلة لا تحتسبها المخالصة ساعة واحدة و30 دقيقة · صافي المستحقات 45,000.00 ر.س',
  },
  // Formulas of the pay group (T-0290 S-B).
  {
    code: 'eos_settlement',
    facts: { termination_type: 'RESIGNATION', net_amount: 4_500_000, award_by_formula: 4_250_000, leave_raised_to_rules: 90_000, formulas_not_worked_out: 1 },
    shown: [
      ['المكافأة بمعادلة مجموعة الرواتب', '42,500.00 ر.س'],
      ['رُفع بدل رصيد الإجازات إلى ما تعطيه قواعد الشركة', '900.00 ر.س'],
      ['معادلات لمجموعة الرواتب تعذّر حسابها، فاحتُسب ما تعطيه قواعد الشركة', '1'],
    ],
    line: `${eosResources.ar.type.RESIGNATION} · صافي المستحقات 45,000.00 ر.س`,
  },
  { code: 'leave', facts: { leave_type_code: 'ANNUAL', days: 5 }, shown: [['عدد الأيام', '5']], line: null },
  { code: 'attendance_correction', facts: { work_date: '2026-12-10' }, shown: [['اليوم المطلوب تصحيحه', '10 ديسمبر 2026']], line: null },
];

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createApprovalsDb();
  const payroll = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(db)]);
  return { client, db, payroll };
}

/** Turns the request that waits for me into one of a built-in type. */
function makeBuiltIn(db: ApprovalsDb, code: string, facts: Record<string, unknown>, entityRef: string | null = ENTITY_REF) {
  const request = db.requests.find((candidate) => candidate.requester_membership_id !== MOCK_ME && candidate.status === 'IN_APPROVAL')!;
  Object.assign(request, { request_type_code: code, facts: asApiObject(facts), entity_ref: entityRef, form_fields: [], answers: null });
  return request;
}

const NOBODY = grantedPermissions([]);

/** No raw key and no raw code or halalas of these facts anywhere on the page. */
function expectNothingRaw(facts: Record<string, unknown>) {
  const text = document.body.textContent ?? '';
  for (const [key, value] of Object.entries(facts)) {
    if (key.includes('_')) expect(text).not.toContain(key);
    if (typeof value === 'number' && value >= 10_000) expect(text).not.toContain(String(value));
    if (typeof value === 'string' && /^[A-Z]+(_[A-Z]+)+/.test(value)) expect(text).not.toContain(value);
  }
}

describe('facts of the built-in request types (T-0184)', () => {
  it.each(BUILT_IN)('$code: the request page names every fact', async ({ code, facts, shown }) => {
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, code, facts);
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: NOBODY });
    const details = within(await screen.findByRole('region', { name: 'تفاصيل الطلب' }));
    for (const [label, value] of shown) {
      expect(details.getByText(label, { selector: 'dt' }).nextElementSibling).toHaveTextContent(value);
    }
    expect(details.queryByText(/لا تظهر هنا/)).toBeNull();
    expectNothingRaw(facts);
  });

  it.each(BUILT_IN.filter((item) => item.line))('$code: the inbox row and the decision dialog say what it is about', async ({ code, facts, line }) => {
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, code, facts);
    const { user } = renderScreen(<InboxPage />, { client, permissions: NOBODY });
    const table = await screen.findByRole('table', { name: /بانتظار قراري|تنتظر/ });
    const row = within(table)
      .getAllByRole('link')
      .find((link) => link.getAttribute('data-request-link') === request.id)!
      .closest('tr')!;
    expect(row).toHaveTextContent(line!);
    expectNothingRaw(facts);
    await user.click(within(row).getAllByRole('button')[0]!);
    expect(await screen.findByRole('dialog')).toHaveTextContent(line!);
  });

  it('counts a fact it has no name for and never prints it; words a person wrote are shown', () => {
    expect(readFacts('payroll_run', { month: '2026-12', net_total: 28228851, brand_new_total: 30000000, SOME_CODE: 'NEW_CODE' })).toMatchObject({
      rows: [
        { label: 'month', value: { kind: 'month', month: '2026-12' } },
        { label: 'net_total', value: { kind: 'money', halalas: 28228851 } },
      ],
      texts: [],
      hidden: 2,
    });
    // A value that is not what the server documents is not guessed at.
    expect(readFacts('payroll_run', { month: 'soon', net_total: '12' })).toMatchObject({ rows: [], hidden: 2 });
    expect(readFacts('loan', { kind: 'CAR', warnings: 'PROBATION,NEW_ONE' })).toMatchObject({ rows: [], hidden: 2 });
    expect(readFacts('loan_change', { months: '2027-03,soon', effect: 'NEW_ONE' })).toMatchObject({ rows: [], hidden: 2 });
    // A company's own type: free text without its key; the answers of a form (`f1`) are shown elsewhere.
    expect(readFacts('letters.salary', { purpose: 'خطاب للبنك', amount: 500, f1: 7, ref: ENTITY_REF, state: 'on_hold' })).toEqual({
      rows: [],
      texts: ['خطاب للبنك'],
      hidden: 3,
    });
    expect(readFacts('toString', { constructor: 5 })).toEqual({ rows: [], texts: [], hidden: 1 });
    expect(readFacts('loan', null)).toEqual({ rows: [], texts: [], hidden: 0 });
  });

  it('leave: a half day never shows "number of days 1" beside the half (q880-2)', async () => {
    const facts = { leave_type_code: 'ANNUAL', days: 1, day_part: 'FIRST_HALF' };
    // Not a row, not free text, and not counted as something kept back.
    expect(readFacts('leave', facts)).toEqual({ rows: [], texts: [], hidden: 0 });
    expect(readFacts('leave', { leave_type_code: 'ANNUAL', days: 1, day_part: null })).toMatchObject({ rows: [{ label: 'days' }], hidden: 0 });
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'leave', facts);
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: NOBODY });
    const details = within(await screen.findByRole('region', { name: 'تفاصيل الطلب' }));
    expect(details.queryByText('عدد الأيام')).toBeNull();
    expect(details.queryByText(/لا تظهر هنا/)).toBeNull();
    expectNothingRaw(facts);
  });

  it('short_absence: the line has the day, the hours, the minutes and the month beside the limit (T-0207)', async () => {
    const facts = { work_date: '2026-12-14', from_time: '15:00', to_time: '17:00', minutes: 120, month_minutes: 300, limit_minutes: 240 };
    expect(readFacts('short_absence', facts)).toMatchObject({
      rows: [
        { label: 'absence_date', value: { kind: 'date' } },
        { label: 'absence_hours', value: { kind: 'hours', from: '15:00', to: '17:00' } },
        { label: 'absence_minutes', value: { kind: 'minutes', minutes: 120 } },
        { label: 'absence_month', value: { kind: 'monthMinutes', minutes: 300, limit: 240 } },
      ],
      hidden: 0,
    });
    expect(readFacts('short_absence', { ...facts, to_time: 'late', minutes: -1 })).toMatchObject({ hidden: 2 });
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'short_absence', facts);
    renderScreen(<InboxPage />, { client, permissions: NOBODY });
    const table = await screen.findByRole('table', { name: /بانتظار قراري|تنتظر/ });
    const row = within(table)
      .getAllByRole('link')
      .find((link) => link.getAttribute('data-request-link') === request.id)!
      .closest('tr')!;
    expect(row).toHaveTextContent('14 ديسمبر 2026 · 15:00 – 17:00 · ساعتان · مجموع الشهر 5 ساعات من حد 4 ساعات، فوق الحد');
    expectNothingRaw(facts);
  });

  it('overtime_request: the line has the day, the minutes asked for and what was counted when asked (T-0207)', async () => {
    const facts = { work_date: '2026-12-14', minutes: 180, worked_minutes: 120 };
    expect(readFacts('overtime_request', facts)).toMatchObject({
      rows: [
        { label: 'overtime_date', value: { kind: 'date' } },
        { label: 'overtime_minutes', value: { kind: 'minutes', minutes: 180 } },
        { label: 'overtime_worked', value: { kind: 'minutes', minutes: 120 } },
      ],
      hidden: 0,
    });
    // Asked before the day: nothing was counted yet, and the fact is simply not there.
    expect(readFacts('overtime_request', { work_date: '2026-12-14', minutes: 60 }).rows).toHaveLength(2);
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'overtime_request', facts);
    renderScreen(<InboxPage />, { client, permissions: NOBODY });
    const table = await screen.findByRole('table', { name: /بانتظار قراري|تنتظر/ });
    const row = within(table)
      .getAllByRole('link')
      .find((link) => link.getAttribute('data-request-link') === request.id)!
      .closest('tr')!;
    expect(row).toHaveTextContent('14 ديسمبر 2026 · 3 ساعات · المحسوب وقت الطلب ساعتان');
    expectNothingRaw(facts);
  });

  it('business_trip: the line has the city, the first day and the number of days (T-0270)', async () => {
    const facts = { city: 'الرياض', first_day: '2027-01-10', last_day: '2027-01-12', days: 3, allowances: 'ACCOMMODATION,FOOD' };
    expect(readFacts('business_trip', facts)).toMatchObject({
      rows: [{ label: 'trip_city' }, { label: 'trip_first_day' }, { label: 'trip_last_day' }, { label: 'days' }, { label: 'trip_allowances', value: { keys: ['tripAllowance.ACCOMMODATION', 'tripAllowance.FOOD'] } }],
      texts: [],
      hidden: 0,
    });
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'business_trip', facts);
    renderScreen(<InboxPage />, { client, permissions: NOBODY });
    await waitFor(() => expect(document.querySelector(`[data-request-link="${request.id}"]`)?.closest('tr')).toHaveTextContent(/الرياض · .*10 يناير 2027 · عدد الأيام 3/));
  });

  it.each([true, false, 'YES', 'NO'])('flight_ticket: the line has the year and the number of tickets; paid this year as %s is a yes or no (T-0297)', async (paid) => {
    const facts = { ticket_year: 2027, ticket_count: 3, family_members: 2, hire_date: '2024-05-01', ticket_paid_this_year: paid };
    expect(readFacts('flight_ticket', facts)).toMatchObject({
      rows: [{ value: { kind: 'text', text: '2027' } }, { value: { kind: 'count', n: 3 } }, { label: 'ticket_family' }, { label: 'ticket_hired' }, { label: 'ticket_paid', value: { keys: [`yesNo.${paid === true || paid === 'YES' ? 'YES' : 'NO'}`] } }],
      texts: [],
      hidden: 0,
    });
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'flight_ticket', facts);
    renderScreen(<InboxPage />, { client, permissions: NOBODY });
    await waitFor(() => expect(document.querySelector(`[data-request-link="${request.id}"]`)?.closest('tr')).toHaveTextContent(/2027 · عدد التذاكر 3/));
  });

  it('the page says that something is missing instead of showing the key', async () => {
    const { client, db } = mockApi();
    const request = makeBuiltIn(db, 'loan', { principal: 100_000, brand_new_total: 999_999 });
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: NOBODY });
    expect(await screen.findByText('في الطلب معلومة أخرى لا تظهر هنا. اسأل مقدّم الطلب عنها قبل القرار.')).toBeInTheDocument();
    expectNothingRaw({ brand_new_total: 999_999 });
  });

  it('has a label per fact, and the same names as the modules the facts come from', () => {
    for (const locale of ['ar', 'en'] as const) {
      const { label, value } = approvalsResources[locale].fact;
      expect(FACT_LABELS.filter((key) => !label[key])).toEqual([]);
      expect(value.letterType).toEqual(lettersResources[locale].type);
      expect(value.letterLanguage).toEqual(lettersResources[locale].language);
      expect(value.loanKind).toEqual(loansResources[locale].kind);
      expect(value.settleEffect).toMatchObject(loansResources[locale].settle.effect);
      expect(value.penaltyKind).toEqual(disciplineResources[locale].penaltyKind);
      // The step of the rule, which stops at its last: not how many times it happened (T-0299).
      expect(Object.keys(value.occurrence)).toEqual(['1', '2', '3', '4', '5', '6', '7', '8', '9', '10']);
      expect(value.terminationType).toEqual(eosResources[locale].type);
    }
  });
});

describe('a payroll run waiting for approval (T-0184)', () => {
  const FACTS = { month: '2026-11', employee_count: 5, net_total: 28228851 };

  function payrollRequest(api: ReturnType<typeof mockApi>) {
    const run = api.payroll.runs[0]!;
    const request = makeBuiltIn(api.db, 'payroll_run', FACTS, run.id);
    Object.assign(run, {
      approval_request_id: request.id,
      status: 'REVIEWED',
      month: '2026-11',
      employee_count: 5,
      gross_total: 30_000_000,
      deduction_total: 1_771_149,
      net_total: 28228851,
      warning_count: 2,
    });
    return { run, request };
  }

  it('shows entity, month in words, employees and the three totals in riyals, and the way to the run', async () => {
    const api = mockApi();
    const { run, request } = payrollRequest(api);
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    const card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(await card.findByText('282,288.51')).toBeInTheDocument();
    expect(card.getByText('300,000.00')).toBeInTheDocument();
    expect(card.getByText('17,711.49')).toBeInTheDocument();
    expect(card.getByText('نوفمبر 2026')).toBeInTheDocument();
    expect(card.getByText('عدد الموظفين', { selector: 'dt' }).nextElementSibling).toHaveTextContent('5');
    expect((await card.findByText('الكيان النظامي', { selector: 'dt' })).nextElementSibling?.textContent).toMatch(/\p{L}/u);
    expect(card.getByText(/في المسير موظفان لديهما تنبيهات/)).toBeInTheDocument();
    expect(card.getByRole('link', { name: 'افتح المسير' })).toHaveAttribute('href', `/payroll/runs/${run.id}`);
    expectNothingRaw(FACTS);
  });

  it('says whom the run pays when the request carries it, and that the sums are of the whole run; a request of before says it of its net', async () => {
    const api = mockApi();
    const { request } = payrollRequest(api);
    const show = () => renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, permissions: NOBODY });
    const before = show();
    let card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(card.getByText('صافي المسير كله').nextElementSibling).toHaveTextContent('282,288.51');
    expect(card.getByText(/^عدد الموظفين والمبالغ للمسير كله/)).toBeInTheDocument();
    before.unmount();
    Object.assign(request, { facts: { ...request.facts, gross_total: 30_000_000, left_out_people: 1, paid_net_total: 20_000_000, attendance_left_out_people: 3, attendance_left_out_days: 12, raises_without_past_count: 2 } });
    show();
    card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    const valueOf = (label: string) => card.getByText(label, { selector: 'dt' }).nextElementSibling;
    expect(valueOf('موظفون يُصرف لهم')).toHaveTextContent(/^4$/);
    expect(valueOf('المستبعدون')).toHaveTextContent(/^1$/);
    expect(valueOf('صافي الرواتب')).toHaveTextContent('200,000.00');
    expect(valueOf('أيام فيها بصمات لا يحسبها هذا المسير')).toHaveTextContent('12');
    expect(valueOf('زيادات سُجّلت دون صرفها عن أشهر سابقة')).toHaveTextContent(/^2$/);
    expect(card.queryByText('282,288.51')).toBeNull();
    expect(card.getByText(/^إجمالي الاستحقاقات والخصومات للمسير كله/)).toBeInTheDocument();
  });

  it('the one line names the net of those paid and who is left out, else the net of the whole run', () => {
    const line = (facts: object) => readFacts('payroll_run', facts).rows.filter((row) => row.line).map((row) => row.key);
    expect(line({ net_total: 9 })).toEqual(['net_total']);
    expect(line({ net_total: 9, paid_net_total: 7, left_out_people: 1 })).toEqual(['paid_net_total', 'left_out_people']);
    expect(line({ net_total: 9, paid_net_total: 9, left_out_people: 0 })).toEqual(['paid_net_total']);
    // The amounts are kept from this reader.
    expect(line({ left_out_people: 2 })).toEqual(['left_out_people']);
    // Raises whose closed months are not paid: in the row of the inbox too, where the run can be approved (q1140-3).
    expect(line({ net_total: 9, raises_without_past_count: 2 })).toEqual(['raises_without_past_count', 'net_total']);
    expect(line({ net_total: 9, raises_without_past_count: 0 })).toEqual(['net_total']);
  });

  it('without the right to the run: month, employees and net from the request, no link', async () => {
    const api = mockApi();
    const { request } = payrollRequest(api);
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, permissions: NOBODY });
    const card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(card.getByText('282,288.51')).toBeInTheDocument();
    expect(card.getByText('نوفمبر 2026')).toBeInTheDocument();
    expect(card.getByText(/لا تملك صلاحية فتح المسير/)).toBeInTheDocument();
    expect(card.queryByRole('link')).toBeNull();
  });

  it('a run that could not be loaded keeps the request figures and offers another try', async () => {
    const api = mockApi([http.get('*/v1/payroll/runs/:id', () => HttpResponse.error())]);
    const { request } = payrollRequest(api);
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client });
    const card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(await card.findByRole('button', { name: 'حاول مرة أخرى' })).toBeInTheDocument();
    expect(card.getByText('282,288.51')).toBeInTheDocument();
  });

  it('a run that was corrected and sent again never lends its new numbers to the old request', async () => {
    const api = mockApi();
    const { run, request } = payrollRequest(api);
    Object.assign(run, { approval_request_id: ENTITY_REF, net_total: 1_000_000, gross_total: 1_100_000 });
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client });
    const card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(await card.findByText(/تغيّر المسير بعد هذا الطلب/)).toBeInTheDocument();
    expect(card.getByText('282,288.51')).toBeInTheDocument();
    expect(card.queryByText('11,000.00')).toBeNull();
  });

  it('the inbox row says month and net; the path names the roles', async () => {
    const api = mockApi();
    const { request } = payrollRequest(api);
    const page = renderScreen(<InboxPage />, { client: api.client });
    const row = (await screen.findByText(/نوفمبر 2026/)).closest('tr')!;
    expect(row).toHaveTextContent('نوفمبر 2026 · صافي المسير كله 282,288.51 ر.س');
    page.unmount();

    Object.assign(request, {
      assignee_membership_id: null,
      assignee: null,
      assignee_role_code: 'owner',
      steps: [{ actor: 'ROLE', role_code: 'owner', sla_days: 2, on_timeout: 'ESCALATE' }],
      current_step: 1,
    });
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client });
    const path = within(await screen.findByRole('region', { name: 'مسار الموافقة' }));
    expect(path.getByRole('listitem')).toHaveTextContent(approvalsResources.ar.detail.role.owner);
    expect(path.getByRole('listitem')).toHaveTextContent('يومان');
    expect(path.queryByText(/owner/)).toBeNull();
  });

  it('the inbox row and all three decision dialogs name the legal entity; an older request has none (T-0187)', async () => {
    const api = mockApi();
    const { request } = payrollRequest(api);
    const line = 'نوفمبر 2026 · صافي المسير كله 282,288.51 ر.س';
    async function expectEverywhere(said: string) {
      const page = renderScreen(<InboxPage />, { client: api.client, permissions: NOBODY });
      const row = (await screen.findByText(/نوفمبر 2026/)).closest('tr')!;
      expect(within(row).getByText(/نوفمبر 2026/)).toHaveTextContent(said);
      for (const action of ['اعتماد', 'إعادة للتعديل', 'رفض']) {
        await page.user.click(within(row).getByText(action, { selector: 'button' }));
        const dialog = within(await screen.findByRole('dialog'));
        expect(dialog.getByText(/نوفمبر 2026/).textContent).toBe(said);
        await page.user.keyboard('{Escape}');
        await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      }
      page.unmount();
    }
    Object.assign(request, {
      facts: asApiObject({ ...FACTS, legal_entity_name_ar: 'شركة المثال - جدة', legal_entity_name_en: 'Example Co. - Jeddah' }),
    });
    await expectEverywhere(`شركة المثال - جدة · ${line}`);
    Object.assign(request, { facts: asApiObject(FACTS) });
    await expectEverywhere(line);
  });

  it('a role the company made itself goes by its own name, or by "a company role" when the list is closed', async () => {
    const step = { actor: 'ROLE', role_code: 'finance_lead', sla_days: 0, on_timeout: 'ESCALATE' };
    const open = mockApi();
    open.db.roles.push({ ...open.db.roles[0]!, code: 'finance_lead', name_ar: 'مسؤول المالية', name_en: 'Finance lead' });
    const first = payrollRequest(open).request;
    Object.assign(first, { steps: [step] });
    const page = renderScreen(<RequestDetailPage id={first.id} />, { client: open.client });
    expect(await screen.findByText(/مسؤول المالية/)).toBeInTheDocument();
    page.unmount();

    const closed = mockApi([
      http.get('*/v1/access/roles', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    const second = payrollRequest(closed).request;
    Object.assign(second, { steps: [step] });
    renderScreen(<RequestDetailPage id={second.id} />, { client: closed.client });
    expect(await screen.findByText(/دور خاص بالشركة/)).toBeInTheDocument();
    expect(screen.queryByText(/finance_lead/)).toBeNull();
  });
});
