import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { setDetails } from '@/mocks/payrollDetailsMock';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, runColumnsOf } from '@/mocks/payrollHandlers';
import { mockLoanTypeId } from '@/mocks/loanColumns';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { Payslip } from '../payrollTypes';
import { fileColumns } from '../amountParts';
import { type ColumnId, DEFAULT_VIEW, loadView, saveView, viewKey } from '../tableView';
import { columnRule } from './columnRules';
import { toggleColumns } from './runPageTestKit';

// What the server sends about the people of a run since T-0278 S10, in the table of both looks and in the drawer (S11).
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const PAY = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.companyRead];
const HR = grantedPermissions([...PAY, PERMISSION.employeeRead]);
const TABLE = { name: /^(رواتب الموظفين في هذا المسير|Employee pay in this run)/ };
let wide = true;

beforeEach(() => {
  wide = true;
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

function setup(change: (slips: Payslip[], db: PayrollDb) => void = () => {}, extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const slips = db.payslips.get(run.id)!;
  change(slips, db);
  /** What the page asked for, one entry for each reading of payslips. */
  const asked: URLSearchParams[] = [];
  const spy = http.get('*/v1/payroll/runs/:runId/payslips', ({ request }) => {
    asked.push(new URL(request.url).searchParams);
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const employeeOf = (slip: Payslip) => people.employees.find(({ id }) => id === slip.employee_id)!;
  return { db, run, slips, asked, employeeOf, show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
}

const table = async () => within(await screen.findByRole('table', TABLE));
const columns = () => [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column')!);
const rowOf = (slip: Payslip) => document.querySelector<HTMLElement>(`[data-employee="${slip.employee_id}"]`)!;
const cellOf = (slip: Payslip, column: string) => rowOf(slip).children[columns().indexOf(column) + 1]!;
const footOf = (column: string) => document.querySelector('tfoot tr')!.children[columns().indexOf(column) + 1]!;
const between = (from: string, to: string) => columns().slice(columns().indexOf(from), columns().indexOf(to) + 1);

describe('the new columns', () => {
  it('stand where they belong in the new look, with what the server sent', async () => {
    const { slips, employeeOf, show } = setup((_, db) => {
      db.people.employees[0]!.iban = 'SA0380000000608010167519';
    });
    show();
    await table();
    await waitFor(() => expect(cellOf(slips[0]!, 'account')).toHaveTextContent(/^\*+7519$/));
    expect(between('DEDUCTION:GOSI_EMPLOYEE', 'establishment')).toEqual(['DEDUCTION:GOSI_EMPLOYEE', 'employer', 'insurableWage', 'insuranceTotal', 'establishment']);
    expect(between('bank', 'payment')).toEqual(['bank', 'account', 'payment']);
    const insurance = slips[0]!.social_insurance!;
    expect(cellOf(slips[0]!, 'insurableWage')).toHaveTextContent(formatSar(insurance.insurable_wage!));
    expect(cellOf(slips[0]!, 'insuranceTotal')).toHaveTextContent(formatSar(insurance.employee_share + insurance.employer_share));
    expect(cellOf(slips[0]!, 'establishment')).toHaveTextContent(/شركة المثال للتجارةرقم الاشتراك: 900000001/);
    // Nobody typed it: the server reads it from the IBAN.
    expect(cellOf(slips[0]!, 'bank')).toHaveTextContent(/^مصرف الراجحي$/);
    // Nothing of a whole number is on the page.
    expect(document.body.textContent).not.toContain(employeeOf(slips[0]!).iban!);
    for (const id of ['insurableWage', 'insuranceTotal'] as const) {
      const sum = slips.reduce((total, slip) => total + (id === 'insurableWage' ? slip.social_insurance!.insurable_wage! : slip.social_insurance!.total), 0);
      expect(footOf(id)).toHaveTextContent(formatSar(sum));
    }
  });

  it('the ID number and the business unit are added in the settings of the table, in both looks', async () => {
    const { slips, employeeOf, db, show } = setup();
    const { user } = show();
    await table();
    await toggleColumns(user, 'رقم الهوية أو الإقامة', 'وحدة العمل');
    const idNumber = employeeOf(slips[0]!).national_id!;
    await waitFor(() => expect(cellOf(slips[0]!, 'idNumber')).toHaveTextContent(`******${idNumber.slice(-4)}`));
    const unit = db.people.catalogues.units.find(({ id }) => id === employeeOf(slips[0]!).business_unit_id);
    expect(cellOf(slips[0]!, 'businessUnit')).toHaveTextContent(unit ? unit.name_ar : '— بلا وحدة');
    expect(columns().indexOf('idNumber')).toBeLessThan(columns().indexOf('EARNING:BASIC'));

    await user.click(screen.getByRole('switch', { name: 'جدول الرواتب الجديد' }));
    await waitFor(() => expect(columns()).not.toContain('account'));
    await toggleColumns(user, 'رقم الهوية أو الإقامة', 'الحساب البنكي', 'الأجر الخاضع للتأمينات', 'إجمالي التأمينات', 'منشأة التأمينات', 'التكلفة');
    await waitFor(() => expect(cellOf(slips[0]!, 'idNumber')).toHaveTextContent(idNumber.slice(-4)));
    expect(cellOf(slips[0]!, 'insurableWage')).toHaveTextContent(formatSar(slips[0]!.social_insurance!.insurable_wage!));
    expect(new Set(columns()).size).toBe(columns().length);
    expect(rowOf(slips[0]!).children).toHaveLength(columns().length + 1);
  });

  it('the short table can have them too', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, layout: 'compact', columns: ['account', 'insurableWage', 'insuranceTotal', 'net'] });
    const { slips, show } = setup();
    show();
    const page = await table();
    await waitFor(() => expect(rowOf(slips[0]!)).toHaveTextContent(/\*{4}/));
    expect(page.getByRole('columnheader', { name: 'الأجر الخاضع للتأمينات' })).toBeInTheDocument();
    expect(rowOf(slips[0]!)).toHaveTextContent(formatSar(slips[0]!.social_insurance!.insurable_wage!));
  });

  it('the cost is the server\'s, and its sign says what is in it and what is not', async () => {
    const { db, run, slips, show } = setup();
    const { user } = show();
    await table();
    await toggleColumns(user, 'التكلفة');
    const { totals } = runColumnsOf(db, run.id, slips);
    expect(footOf('cost')).toHaveTextContent(formatSar(totals.cost));
    await user.click(screen.getByRole('button', { name: 'كيف يُحسب عمود التكلفة' }));
    expect(await screen.findByRole('tooltip')).toHaveTextContent(/ناقص الخصومات، زائد حصة المنشأة.*السلف المصروفة وأقساط السلف المخصومة ليست في هذا الرقم.*حصة الموظف في التأمينات من الخصومات، فهي ليست في هذا الرقم/);
    expect(columnRule('cost', undefined)).toHaveLength(3);
  });

  it('sorts by an amount and by a word; who has none is last both ways', async () => {
    const { slips, show } = setup((all) => {
      all[1]!.social_insurance = null;
      all[2]!.social_insurance!.insurable_wage = null;
    });
    const { user } = show();
    await table();
    const order = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => slips.findIndex((slip) => slip.employee_id === row.getAttribute('data-employee')));
    const head = within(document.querySelector<HTMLElement>('[data-column="insurableWage"]')!).getByRole('button', { name: /^الأجر الخاضع/ });
    for (let press = 0; press < 2; press += 1) {
      head.focus();
      await user.keyboard('{Enter}');
      expect(order().slice(-2)).toEqual([1, 2]);
    }
    expect(document.querySelector('[data-column="insurableWage"]')).toHaveAttribute('aria-sort');
  });

  it('English has its own words', async () => {
    const { slips, show } = setup();
    show(HR, 'en');
    const page = await table();
    for (const name of ['Insurable wage', 'Total social insurance', 'Insurance establishment', 'Bank', 'Bank account']) expect(page.getByRole('columnheader', { name })).toBeInTheDocument();
    await waitFor(() => expect(cellOf(slips[0]!, 'bank')).toHaveTextContent(/^Al Rajhi Bank$/));
    expect(cellOf(slips[0]!, 'establishment')).toHaveTextContent('Registration no. 900000001');
  });
});

describe('what is not known', () => {
  it('is a dash with the reason, never 0.00', async () => {
    const { slips, show } = setup((all, db) => {
      db.damagedIdentity = new Set([all[0]!.employee_id]);
      setDetails(db.people, all[1]!.employee_id, { salary_destination: 'CASH' });
      db.people.employees.find(({ id }) => id === all[2]!.employee_id)!.iban = null;
      all[1]!.social_insurance = null;
      all[2]!.social_insurance!.insurable_wage = null;
    });
    show();
    await table();
    await waitFor(() => expect(cellOf(slips[0]!, 'account')).toHaveTextContent('— تعذّرت قراءته'));
    expect(cellOf(slips[0]!, 'EARNING:BASIC')).not.toHaveTextContent('—');
    expect(cellOf(slips[1]!, 'account')).toHaveTextContent('— يُصرف نقدًا');
    expect(cellOf(slips[2]!, 'account')).toHaveTextContent('— لا حساب مسجل');
    expect(cellOf(slips[1]!, 'insurableWage')).toHaveTextContent('— لا تأمينات له');
    expect(cellOf(slips[2]!, 'insurableWage')).toHaveTextContent('— لم يُحفظ في حساب سابق');
    expect(footOf('insurableWage')).toHaveTextContent('— غير محفوظ لبعضهم');
    expect(cellOf(slips[1]!, 'establishment')).toHaveTextContent(/^— لا تأمينات له$/);
    expect(cellOf(slips[2]!, 'establishment')).toHaveTextContent('900000001');
  });

  it('the bank: read from a Saudi IBAN, as typed for a foreign account, and why there is none', async () => {
    const change = (all: Payslip[], db: PayrollDb) => {
      const ibanOf = (n: number, code: string) => {
        const person = db.people.employees.find(({ id }) => id === all[n]!.employee_id)!;
        person.iban = `SA00${code}000000000000001234`;
      };
      ibanOf(0, '95');
      ibanOf(1, '99');
      setDetails(db.people, all[2]!.employee_id, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '80800000000000001234' });
      setDetails(db.people, all[3]!.employee_id, { salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: '12345678', foreign_bank_name: 'بنك تجريبي' });
    };
    const texts = { ar: ['— البنك غير معروف من رقم الآيبان', '— اسم البنك غير مسجل'], en: ['— Bank not known from the IBAN', '— Bank name not recorded'] };
    for (const locale of ['ar', 'en'] as const) {
      const { slips, show } = setup(change);
      const { unmount } = show(HR, locale);
      await table();
      // Only its English name is confirmed.
      await waitFor(() => expect(cellOf(slips[0]!, 'bank')).toHaveTextContent(/^Emirates NBD$/));
      expect(cellOf(slips[1]!, 'bank')).toHaveTextContent(texts[locale][0]!);
      // An unknown bank is no warning about the payment.
      expect(cellOf(slips[1]!, 'account')).toHaveTextContent(/^\*+1234$/);
      expect(cellOf(slips[2]!, 'bank')).toHaveTextContent(texts[locale][1]!);
      expect(cellOf(slips[3]!, 'bank')).toHaveTextContent(/^بنك تجريبي$/);
      unmount();
    }
  });

  it('the total of the insurable wages is a dash when nobody shown is insured', async () => {
    const { slips, employeeOf, show } = setup((all) => (all[1]!.social_insurance = null));
    const { user } = show();
    await table();
    expect(footOf('insurableWage')).not.toHaveTextContent('—');
    await user.type(screen.getByRole('searchbox'), employeeOf(slips[1]!).full_name_ar);
    await waitFor(() => expect(rowOf(slips[0]!)).toBeNull());
    expect(footOf('insurableWage')).toHaveTextContent(/^— لا أحد منهم له تأمينات$/);
  });

  it('the numbers could not be read at all: the pay stands, it is said, and a second try brings them', async () => {
    let broken = true;
    const { slips, show } = setup(undefined, [
      http.get('*/v1/payroll/runs/:runId/payslips', ({ request }) => (broken && new URL(request.url).searchParams.get('with_identity') ? HttpResponse.error() : undefined)),
    ]);
    const { user } = show();
    await table();
    const line = await screen.findByText(/^تعذّر تحميل أرقام الهويات والحسابات/);
    expect(cellOf(slips[0]!, 'account')).toHaveTextContent('— تعذّر التحميل');
    expect(cellOf(slips[0]!, 'net')).toHaveTextContent(formatSar(slips[0]!.net_amount));
    broken = false;
    await user.click(within(line.closest('[role]') ?? line.parentElement!).getByRole('button'));
    await waitFor(() => expect(cellOf(slips[0]!, 'account')).toHaveTextContent(/\*{4}/));
    expect(screen.queryByText(/^تعذّر تحميل أرقام الهويات والحسابات/)).toBeNull();
  });
});

describe('who may see the numbers', () => {
  it('without the right to the employee file there is no such column, and they are not asked for', async () => {
    const { asked, show } = setup();
    const { user } = show(grantedPermissions(PAY));
    await table();
    expect(columns()).toEqual(expect.arrayContaining(['payment', 'insurableWage', 'establishment']));
    for (const id of ['idNumber', 'bank', 'account']) expect(columns()).not.toContain(id);
    expect(asked.every((query) => !query.has('with_identity'))).toBe(true);
    await user.click(screen.getByRole('button', { name: 'تخصيص العرض' }));
    const drawer = within(await screen.findByRole('dialog', { name: 'تخصيص جدول الرواتب' }));
    for (const part of drawer.queryAllByRole('button', { expanded: false })) await user.click(part);
    expect(drawer.queryByRole('checkbox', { name: /الهوية|الحساب البنكي/ })).toBeNull();
  });

  it('the right in one department only: the server sends none, and the columns go', async () => {
    const { asked, show } = setup((_, db) => (db.hidesIdentity = true));
    show();
    await table();
    expect(asked[0]!.get('with_identity')).toBe('true');
    await waitFor(() => expect(columns()).not.toContain('account'));
    expect(columns()).toContain('payment');
  });

  it('they are asked for only while a column shows them, and never for the list of a phone', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, extra: ['payment'] });
    const { asked, slips, show } = setup();
    const { user, unmount } = show();
    await table();
    expect(asked.some((query) => query.has('with_identity'))).toBe(false);
    await toggleColumns(user, 'الحساب البنكي');
    // The amounts stay on screen while the numbers are read.
    expect(rowOf(slips[0]!)).toHaveTextContent(formatSar(slips[0]!.net_amount));
    await waitFor(() => expect(cellOf(slips[0]!, 'account')).toHaveTextContent(/\*{4}/));
    unmount();

    wide = false;
    window.localStorage.clear();
    asked.length = 0;
    show();
    await table();
    expect(asked.length).toBeGreaterThan(0);
    expect(asked.some((query) => query.has('with_identity'))).toBe(false);
  });

  it('a reader without the company\'s data is not told that a registration number is missing', async () => {
    const without = http.get('*/v1/payroll/runs/:runId/payslips', async ({ request }) => {
      const url = new URL(request.url);
      if (url.searchParams.has('x')) return undefined;
      return HttpResponse.json({ items: slipsNow, page: { has_more: false, next_cursor: null }, employees: [], establishment: { legal_entity_id: 'e', name_ar: 'منشأة', name_en: 'Est.' } });
    });
    let slipsNow: Payslip[] = [];
    const page = setup((all) => (slipsNow = all), [without]);
    const first = page.show(grantedPermissions([PERMISSION.payrollRunRead]));
    await table();
    expect(cellOf(page.slips[0]!, 'establishment')).toHaveTextContent(/^منشأة$/);
    first.unmount();
    page.show();
    await table();
    expect(cellOf(page.slips[0]!, 'establishment')).toHaveTextContent('رقم الاشتراك غير مسجل');
  });
});

describe('the drawer of one person', () => {
  const open = async (user: ReturnType<ReturnType<typeof setup>['show']>['user'], name: string) => {
    await user.click(within(await screen.findByRole('table', TABLE)).getByRole('button', { name }));
    return within(await screen.findByRole('dialog', { name }));
  };

  it('has his masked numbers, read for him alone when the table has none, and his insurance', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, extra: [] });
    const { asked, slips, employeeOf, show } = setup();
    const { user } = show();
    await table();
    const person = employeeOf(slips[0]!);
    const drawer = await open(user, person.full_name_ar);
    expect(await drawer.findByText(`******${person.national_id!.slice(-4)}`)).toBeInTheDocument();
    expect(asked.at(-1)!.get('employee_id')).toBe(person.id);
    expect(drawer.getByText('البنك').nextSibling).toHaveTextContent(/^مصرف الراجحي$/);
    const section = within(drawer.getByRole('region', { name: 'التأمينات' }));
    expect(section.getByText('الأجر الخاضع للتأمينات').nextSibling).toHaveTextContent(formatSar(slips[0]!.social_insurance!.insurable_wage!));
    expect(section.getByText('إجمالي التأمينات').nextSibling).toHaveTextContent(formatSar(slips[0]!.social_insurance!.total));
    expect(section.getByText('منشأة التأمينات').nextSibling).toHaveTextContent('900000001');
  });

  it('the old look reads them only when the folded part is opened, and once', async () => {
    wide = false;
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { asked, slips, employeeOf, show } = setup();
    const { user } = show();
    await table();
    const person = employeeOf(slips[0]!);
    const drawer = await open(user, person.full_name_ar);
    const readings = () => asked.filter((query) => query.has('with_identity')).length;
    await new Promise((done) => setTimeout(done, 50));
    expect(readings()).toBe(0);
    const more = drawer.getByText('المزيد عن راتبه هذا الشهر');
    await user.click(more);
    expect(await drawer.findByText(`******${person.national_id!.slice(-4)}`)).toBeVisible();
    await user.click(more);
    await user.click(more);
    await new Promise((done) => setTimeout(done, 50));
    expect(readings()).toBe(1);
  });

  it('waits for the table while that reads them, and does not read them again', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, extra: [] });
    let release = () => {};
    const held = new Promise<void>((done) => (release = done));
    const { asked, slips, employeeOf, show } = setup(undefined, [
      http.get('*/v1/payroll/runs/:runId/payslips', async ({ request }) => {
        if (new URL(request.url).searchParams.has('with_identity')) await held;
        return undefined;
      }),
    ]);
    const { user } = show();
    await table();
    await toggleColumns(user, 'الحساب البنكي');
    const person = employeeOf(slips[0]!);
    const drawer = await open(user, person.full_name_ar);
    await new Promise((done) => setTimeout(done, 50));
    release();
    expect(await drawer.findByText(`******${person.national_id!.slice(-4)}`)).toBeInTheDocument();
    const readings = asked.filter((query) => query.has('with_identity'));
    expect(readings).toHaveLength(1);
    expect(readings[0]!.has('employee_id')).toBe(false);
  });

  it('on a phone and in the old look too; without the right nothing is said about the numbers', async () => {
    wide = false;
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { asked, slips, employeeOf, show } = setup((all) => (all[0]!.social_insurance = null));
    const { user } = show(grantedPermissions(PAY));
    await table();
    const drawer = await open(user, employeeOf(slips[0]!).full_name_ar);
    await user.click(drawer.getByText('المزيد عن راتبه هذا الشهر'));
    expect(drawer.getByText('لا تأمينات له في هذا المسير.')).toBeVisible();
    expect(drawer.queryByText('رقم الهوية أو الإقامة')).toBeNull();
    expect(asked.some((query) => query.has('with_identity'))).toBe(false);
  });
});

describe('the last day of service and the loans', () => {
  it('the last day comes with the payslips, also for who does not read the employee list', async () => {
    const { run, slips, show } = setup((all, db) => {
      db.people.employees.find(({ id }) => id === all[0]!.employee_id)!.end_date = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!.period_end;
    });
    show(grantedPermissions(PAY));
    await table();
    expect(within(rowOf(slips[0]!)).getByText(run.period_end < todayCivilDate() ? 'تم إنهاء خدمته' : 'ستنتهي خدمته')).toBeInTheDocument();
  });

  it('the column of a loan has the name of its type', async () => {
    const { show } = setup((all) => {
      const slip = all[0]!;
      slip.lines.push({ ...slip.lines[0]!, code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION', amount: 10_000 });
      slip.facts.sources = [{ code: 'LOAN_INSTALLMENT', record_kind: 'LOAN', record_id: 'l', amount: 10_000, loan_type: { kind: 'LOAN', name_ar: 'سلفة شخصية', name_en: 'Personal loan' } }];
    });
    show();
    const page = await table();
    expect(page.getByRole('columnheader', { name: 'سلفة شخصية' })).toBeInTheDocument();
  });

  describe('more than one type of loan in the run (T-0280)', () => {
    const CAR = { kind: 'LOAN', name_ar: 'سلفة سيارة', name_en: 'Car loan' } as const;
    const HOME = { kind: 'LOAN', name_ar: 'سلفة سكن', name_en: 'Home loan' } as const;
    const INSTALLMENT = 'DEDUCTION:LOAN_INSTALLMENT';
    const car = `${INSTALLMENT}:${mockLoanTypeId('Car loan')}`;
    const home = `${INSTALLMENT}:${mockLoanTypeId('Home loan')}`;
    const rest = `${INSTALLMENT}:rest`;
    const take = (slip: Payslip, ...parts: Array<[typeof CAR | typeof HOME | null, number]>) => {
      slip.lines.push({ ...slip.lines[0]!, name_ar: null, name_en: null, code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION', amount: parts.reduce((sum, [, amount]) => sum + amount, 0) });
      slip.facts = { ...slip.facts, sources: parts.flatMap(([type, amount], index) => (type ? [{ code: 'LOAN_INSTALLMENT', record_kind: 'LOAN' as const, record_id: `l${index}`, amount, loan_type: type }] : [])) };
    };
    const lend = (all: Payslip[]) => {
      take(all[0]!, [CAR, 10_000], [HOME, 20_000]);
      take(all[1]!, [CAR, 5_000]);
      take(all[2]!, [null, 3_000]);
    };
    const installments = () => columns().filter((id) => id.startsWith(INSTALLMENT));

    it('each has a column with its own amounts and sum; what is of no type stands last, as the server names it', async () => {
      const { slips, show } = setup(lend);
      show();
      const page = await table();
      await waitFor(() => expect(installments()).toHaveLength(3));
      expect(new Set(installments().slice(0, 2))).toEqual(new Set([car, home]));
      expect(installments()[2]).toBe(rest);
      expect(page.getByRole('columnheader', { name: 'سلفة سيارة' })).toBeInTheDocument();
      expect(page.getByRole('columnheader', { name: /\(بلا نوع سلفة\)$/ })).toBeInTheDocument();
      expect(cellOf(slips[0]!, car)).toHaveTextContent(formatSar(10_000));
      expect(cellOf(slips[0]!, home)).toHaveTextContent(formatSar(20_000));
      expect(cellOf(slips[1]!, home)).toHaveTextContent(/^0\.00/);
      expect(cellOf(slips[2]!, rest)).toHaveTextContent(formatSar(3_000));
      expect([car, home, rest].map((id) => footOf(id).textContent)).toEqual([15_000, 20_000, 3_000].map((halalas) => expect.stringContaining(formatSar(halalas))));
    });

    it('a cell of a type opens the whole item under its own name, and the item is hidden as one', async () => {
      const { slips, show } = setup(lend);
      const { user } = show();
      await table();
      await waitFor(() => expect(installments()).toHaveLength(3));
      await user.click(within(cellOf(slips[0]!, home) as HTMLElement).getByRole('button'));
      const drawer = await screen.findByRole('dialog', { name: /سلفة/ });
      expect(drawer).toHaveTextContent(formatSar(30_000));
      await user.keyboard('{Escape}');
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      await toggleColumns(user, 'سلفة');
      await waitFor(() => expect(installments()).toEqual([]));
    });

    it('what is paid out of a type does not carry the name of what is taken back', async () => {
      const { show } = setup((all) => {
        lend(all);
        const slip = all[3]!;
        slip.lines.push({ ...slip.lines[0]!, name_ar: null, name_en: null, code: 'LOAN_PAYOUT', kind: 'EARNING', amount: 70_000 });
        slip.facts = { ...slip.facts, sources: [CAR, HOME].map((type, index) => ({ code: 'LOAN_PAYOUT', record_kind: 'LOAN' as const, record_id: `p${index}`, amount: 35_000, loan_type: type })) };
      });
      show();
      const page = await table();
      await waitFor(() => expect(installments()).toHaveLength(3));
      expect(page.getByRole('columnheader', { name: 'صرف سلفة سيارة' })).toBeInTheDocument();
      expect(page.getByRole('columnheader', { name: 'سلفة سيارة' })).toBeInTheDocument();
      expect(footOf(`EARNING:LOAN_PAYOUT:${mockLoanTypeId('Car loan')}`)).toHaveTextContent(formatSar(35_000));
    });

    it('the file is asked for the same columns', () => {
      expect(fileColumns([car as ColumnId, rest as ColumnId, INSTALLMENT])).toEqual([
        { column: 'ITEM', kind: 'DEDUCTION', code: 'LOAN_INSTALLMENT', loan_type_id: mockLoanTypeId('Car loan') },
        { column: 'ITEM', kind: 'DEDUCTION', code: 'LOAN_INSTALLMENT', loan_type_rest: true },
        { column: 'ITEM', kind: 'DEDUCTION', code: 'LOAN_INSTALLMENT' },
      ]);
    });
  });
});

it('a view kept before these columns gets them once; who takes them out keeps them out', () => {
  window.localStorage.setItem(viewKey('a'), JSON.stringify({ design: 'new', layout: 'grouped', columns: DEFAULT_VIEW.columns, extra: ['workDays', 'payment'], extraOld: ['gross'], hidden: [], sort: null }));
  expect(loadView('a')).toMatchObject({ extra: ['insurableWage', 'insuranceTotal', 'establishment', 'bank', 'account', 'outsideRun', 'notes', 'workDays', 'payment'], extraOld: ['gross'] });
  saveView('a', { ...loadView('a'), extra: ['payment'] });
  expect(loadView('a').extra).toEqual(['payment']);
});
