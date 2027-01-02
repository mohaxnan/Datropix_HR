import { screen, within } from '@testing-library/react';
import { HttpResponse, http, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { payrollDetailsMock, setDetails, storedDetails } from '@/mocks/payrollDetailsMock';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import { PayrollDetailsSection } from './PayrollDetailsSection';
import {
  type DetailsValues,
  type PayrollDetails,
  type PayrollDetailsInput,
  accountGap,
  detailsServerErrors,
  detailsValues,
  droppedNumber,
  fromHint,
  gosiParts,
  isOnFile,
  isOvertaken,
  lastFour,
  overFresh,
  toDetailsInput,
  validateDetails,
} from './payrollDetailsModel';

vi.setConfig({ testTimeout: 20_000 });

const ID = employeeId(0);
const WRITER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);
const CARD = '1234 5678 9012 3456 7890';
// A synthetic foreign IBAN with correct check digits (the ISO 13616 example), and a Saudi one.
const FOREIGN_IBAN = 'GB82WEST12345698765432';

function setup() {
  const db = createPeopleDb({ count: 2 });
  const puts: unknown[] = [];
  const spy: RequestHandler = http.put('*/v1/people/employees/:id/payroll-details', async ({ request }) => {
    puts.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(db)]);
  return { db, client, puts };
}

/** A read of the payroll details with nothing on file (the shape #818 sends). */
const READ: PayrollDetails = {
  employee_id: ID,
  salary_destination: 'BANK_ACCOUNT_KSA',
  account_complete: true,
  has_iban: false,
  iban_masked: null,
  payroll_card_number_masked: null,
  foreign_account_masked: null,
  foreign_bank_bic: null,
  foreign_bank_name: null,
  gosi_prior_periods: null,
  gosi_registered_basic: null,
  gosi_registered_housing: null,
  gosi_registered_commission: null,
  gosi_registered_wage: null,
  gosi_registered_wage_on: null,
};

const values = (over: Partial<DetailsValues> = {}): DetailsValues => ({
  salary_destination: 'BANK_ACCOUNT_KSA',
  payroll_card_number: '',
  foreign_account: '',
  foreign_bank_bic: '',
  foreign_bank_name: '',
  gosi_prior_periods: 'DERIVE',
  gosi_registered_basic: '',
  gosi_registered_housing: '',
  gosi_registered_commission: '',
  legacy_total: null,
  gosi_registered_wage_on: '',
  clear_number: false,
  gosi_registered: 'UNKNOWN',
  gosi_number: '',
  clear_gosi_number: false,
  gosi_registered_on: '',
  gosi_case: '',
  gosi_from: 'BEGINNING',
  gosi_from_month: '',
  gosi_later_facts: null,
  gosi_change_reason: '',
  ...over,
});

beforeEach(() => window.history.replaceState(null, '', '/people/employees/x'));

describe('payroll details form rules (as people::payroll_details)', () => {
  it('sends only the account of the chosen destination, numbers compacted, never a number as null', () => {
    const input = toDetailsInput(values({ salary_destination: 'PAYROLL_CARD', payroll_card_number: CARD, foreign_account: FOREIGN_IBAN }), READ);
    expect(input).toEqual({
      salary_destination: 'PAYROLL_CARD',
      payroll_card_number: '12345678901234567890',
      gosi_prior_periods: null,
      gosi_registered_basic: null,
      gosi_registered_housing: null,
      gosi_registered_commission: null,
      gosi_registered_wage: null,
      gosi_registered_wage_on: null,
    });
  });

  it('an empty number field is left out (the server keeps the number on file); "remove" sends null', () => {
    const card = toDetailsInput(values({ salary_destination: 'PAYROLL_CARD' }), READ);
    expect(card).not.toHaveProperty('payroll_card_number');
    expect(toDetailsInput(values({ salary_destination: 'PAYROLL_CARD', clear_number: true }), READ)).toHaveProperty('payroll_card_number', null);
    // A typed number wins over "remove".
    expect(toDetailsInput(values({ salary_destination: 'PAYROLL_CARD', payroll_card_number: CARD, clear_number: true }), READ).payroll_card_number).toBe('12345678901234567890');
    const abroad = toDetailsInput(values({ salary_destination: 'FOREIGN_BANK_ACCOUNT' }), READ);
    expect(abroad).not.toHaveProperty('payroll_card_number');
    expect(abroad).not.toHaveProperty('foreign_account');
    expect(Object.values(abroad)).not.toContain(undefined);
  });

  it('no total while a typed part does not read as money', () => {
    expect(gosiParts(values({ gosi_registered_basic: '5000', gosi_registered_housing: '1250', gosi_registered_commission: 'abc' })).total).toBeNull();
    expect(gosiParts(values({ gosi_registered_basic: '5000', gosi_registered_housing: '1250', gosi_registered_commission: '' })).total).toBe(625000);
  });

  it('the GOSI parts are the input: the server works out the whole wage, never sent with them', () => {
    const input = toDetailsInput(
      values({ gosi_prior_periods: 'NO', gosi_registered_basic: '5,000', gosi_registered_housing: '1250', gosi_registered_commission: '250.50', gosi_registered_wage_on: '2026-11-01' }),
      READ,
    );
    expect(input).toMatchObject({ gosi_prior_periods: false, gosi_registered_basic: 500000, gosi_registered_housing: 125000, gosi_registered_commission: 25050, gosi_registered_wage_on: '2026-11-01' });
    expect(input).not.toHaveProperty('gosi_registered_wage');
    expect(gosiParts(values({ gosi_registered_basic: '5000', gosi_registered_housing: '1250' })).total).toBe(625000);
  });

  it('a whole wage from before the split is kept while no part is entered and its date stays; no date clears it', () => {
    const legacy = detailsValues({ ...READ, gosi_registered_wage: 700000, gosi_registered_wage_on: '2026-10-01' });
    expect(legacy).toMatchObject({ legacy_total: 700000, gosi_registered_basic: '', gosi_registered_wage_on: '2026-10-01' });
    expect(validateDetails(legacy, READ)).toEqual({});
    expect(toDetailsInput(legacy, READ)).toMatchObject({ gosi_registered_wage: 700000, gosi_registered_basic: null });
    expect(toDetailsInput({ ...legacy, gosi_registered_wage_on: '' }, READ)).toMatchObject({ gosi_registered_wage: null, gosi_registered_wage_on: null });
    const split = detailsValues({ ...READ, gosi_registered_basic: 500000, gosi_registered_housing: 125000, gosi_registered_wage: 625000, gosi_registered_wage_on: '2026-10-01' });
    expect(split).toMatchObject({ legacy_total: null, gosi_registered_basic: '5000', gosi_registered_housing: '1250', gosi_registered_commission: '' });
  });

  it('warns only when leaving a destination that holds a number', () => {
    const card = { ...READ, salary_destination: 'PAYROLL_CARD' as const, payroll_card_number_masked: '****************7890' };
    expect(droppedNumber(card, 'PAYROLL_CARD')).toBeNull();
    expect(droppedNumber(card, 'BANK_ACCOUNT_KSA')).toBe('payroll_card_number');
    expect(droppedNumber({ ...card, payroll_card_number_masked: null }, 'CASH')).toBeNull();
    const abroad = { ...READ, salary_destination: 'FOREIGN_BANK_ACCOUNT' as const, foreign_account_masked: '******************5432' };
    expect(droppedNumber(abroad, 'PAYROLL_CARD')).toBe('foreign_account');
  });

  it.each([
    [{ salary_destination: 'PAYROLL_CARD', payroll_card_number: '1234' }, 'payroll_card_number', 'people:payrollDetails.error.card'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: 'GB00WEST12345698765432' }, 'foreign_account', 'people:payrollDetails.error.foreignAccount'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: 'SA4420000001234567891234' }, 'foreign_account', 'people:payrollDetails.error.SAUDI_IBAN'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_bank_bic: 'ABC' }, 'foreign_bank_bic', 'people:payrollDetails.error.bic'],
    [{ gosi_registered_basic: '5000', gosi_registered_housing: '1000' }, 'gosi_registered_wage_on', 'people:payrollDetails.error.BOTH_OR_NONE'],
    [{ gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_basic', 'people:payrollDetails.error.BOTH_OR_NONE'],
    [{ gosi_registered_basic: '5000', gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_housing', 'people:payrollDetails.error.partsPair'],
    [{ gosi_registered_housing: '1000', gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_basic', 'people:payrollDetails.error.partsPair'],
    [{ gosi_registered_commission: '300', gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_commission', 'people:payrollDetails.error.WITHOUT_BASIC'],
    [{ gosi_registered_basic: 'abc', gosi_registered_housing: '1', gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_basic', 'people:contractForm.error.money'],
  ] as const)('%o → %s', (over, field, key) => {
    expect(validateDetails(values(over as Partial<DetailsValues>), READ)[field]).toBe(key);
  });

  it.each(TYPED_HUNDREDTHS)('a GOSI part typed as %s is read right or refused', (typed, halalas) => {
    const typedValues = values({ gosi_registered_basic: typed, gosi_registered_housing: '1', gosi_registered_wage_on: '2026-11-01' });
    expect(validateDetails(typedValues, READ).gosi_registered_basic).toBe(halalas === null ? 'people:contractForm.error.money' : undefined);
    expect(gosiParts(typedValues).basic).toBe(halalas);
  });

  it('accepts a foreign IBAN with good check digits, a plain foreign account and an 11-character BIC', () => {
    expect(validateDetails(values({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: FOREIGN_IBAN, foreign_bank_bic: 'westgb2lxxx' }), READ)).toEqual({});
    expect(validateDetails(values({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: '000123456789' }), READ)).toEqual({});
  });

  it('maps server refusals to the fields, the parts ones included', () => {
    expect(
      detailsServerErrors([
        { field: 'salary_destination', code: 'CASH_NOT_EXEMPT' },
        { field: 'payroll_card_number', code: 'INVALID_FORMAT' },
        { field: 'nothing_here', code: 'INVALID_FORMAT' },
      ], 'destination'),
    ).toEqual({ salary_destination: 'people:payrollDetails.error.CASH_NOT_EXEMPT', payroll_card_number: 'people:payrollDetails.error.card' });
    expect(
      detailsServerErrors([
        { field: 'gosi_registered_housing', code: 'BOTH_OR_NONE' },
        { field: 'gosi_registered_commission', code: 'WITHOUT_BASIC' },
        { field: 'gosi_registered_wage', code: 'TOTAL_MISMATCH' },
        { field: 'gosi_registered_wage_on', code: 'BOTH_OR_NONE' },
      ], 'insurance'),
    ).toEqual({
      gosi_registered_housing: 'people:payrollDetails.error.partsPair',
      gosi_registered_commission: 'people:payrollDetails.error.WITHOUT_BASIC',
      gosi_registered_basic: 'people:payrollDetails.error.TOTAL_MISMATCH',
      gosi_registered_wage_on: 'people:payrollDetails.error.BOTH_OR_NONE',
    });
  });

  it('says what the payroll reads as missing', () => {
    const base = READ;
    expect(accountGap({ ...base, salary_destination: 'BANK_ACCOUNT_KSA', account_complete: false })).toBe('noIban');
    expect(accountGap({ ...base, salary_destination: 'PAYROLL_CARD', account_complete: false })).toBe('missingAccount');
    expect(accountGap({ ...base, salary_destination: 'CASH', account_complete: false })).toBe('cash');
    expect(accountGap({ ...base, salary_destination: 'PAYROLL_CARD', account_complete: true })).toBeNull();
  });
});

describe('where the salary goes, in the employee file (T-0244 S8)', () => {
  it('shows a bank account in the Kingdom by default, the IBAN masked to its last 4, and no reveal without the right', async () => {
    const api = setup();
    const iban = api.db.employees.find((one) => one.id === ID)!.iban!;
    renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: READER });
    expect(await screen.findByText('حساب بنكي في المملكة')).toBeInTheDocument();
    expect(screen.getByText(`••••••${iban.slice(-4)}`)).toBeInTheDocument();
    expect(screen.queryByText(iban)).toBeNull();
    expect(screen.queryByRole('button', { name: 'اعرض الرقم كاملًا' })).toBeNull();
    // The bullets are not read aloud: the hidden number is named with its last 4.
    expect(screen.getByText(`رقم مخفي ينتهي بـ ${iban.slice(-4)}`)).toHaveClass('sr-only');
    expect(screen.queryByRole('button', { name: 'تعديل جهة الصرف' })).toBeNull();
  });

  it('with people.payroll_details.reveal: shows one whole number on request, hides it again, never stores it', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    const reveals: unknown[] = [];
    const spy: RequestHandler = http.post('*/v1/people/employees/:id/payroll-details/reveal', async ({ request }) => {
      reveals.push(await request.clone().json());
      return undefined;
    });
    const client = createMockApiClient([spy, ...createPeopleHandlers(api.db)]);
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, {
      client,
      permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollDetailsReveal]),
    });
    await user.click(await screen.findByRole('button', { name: 'اعرض الرقم كاملًا' }));
    expect(await screen.findByText('12345678901234567890')).toBeInTheDocument();
    expect(reveals).toEqual([{ field: 'PAYROLL_CARD_NUMBER' }]);
    const stored = [...Object.values(localStorage), ...Object.values(sessionStorage)].join('|');
    expect(stored).not.toContain('12345678901234567890');
    await user.click(screen.getByRole('button', { name: 'أخفِ الرقم' }));
    expect(screen.queryByText('12345678901234567890')).toBeNull();
    expect(screen.getByText('••••••7890')).toBeInTheDocument();
  });

  it('removes the card number on request, and works out the GOSI total from its parts', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    let dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('checkbox', { name: 'احذف رقم بطاقة الراتب المسجّل (ينتهي بـ 7890) عند الحفظ' }));
    expect(dialog.getByText('بلا رقم لا يدخل الموظف ملف البنك حتى يُسجَّل رقم جديد.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت جهة صرف الراتب.')).toBeInTheDocument();
    expect(await screen.findByText(/رقم حساب هذه الطريقة ناقص/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'تعديل بيانات التأمينات' }));
    dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^الأجر الأساسي المسجل في التأمينات/), '5000');
    await user.type(dialog.getByLabelText(/^بدل السكن المسجل في التأمينات/), '1250');
    expect(document.querySelector('[data-gosi-total]')).toHaveTextContent(/^مجموع الأجر المسجل في التأمينات: /);
    // A part that is not a sum of money: no total until it is fixed.
    await user.type(dialog.getByLabelText(/^العمولة المسجلة في التأمينات/), 'x');
    expect(document.querySelector('[data-gosi-total]')).toHaveTextContent(/^$/);
    await user.clear(dialog.getByLabelText(/^العمولة المسجلة في التأمينات/));
    await user.type(dialog.getByLabelText(/^تاريخ التأكد من الأجر المسجل/), '2026-11-01');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    // The wage alone asks for no reason, and no run has to be calculated again.
    expect(await screen.findByText('حُفظت بيانات التأمينات.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ payroll_card_number: null });
    expect(api.puts[1]).toMatchObject({ gosi_registered_basic: 500000, gosi_registered_housing: 125000 });
    expect(storedDetails(api.db, ID)).toMatchObject({ payroll_card_number: null, gosi_registered_wage: 625000 });
  });

  it('changes to a payroll card: checks the 20 digits first, then saves only that number', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^يُصرف الراتب إلى/), 'PAYROLL_CARD');
    const number = dialog.getByLabelText(/^رقم بطاقة الراتب/);
    await user.type(number, '1234');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(number).toHaveAccessibleDescription(/أدخل أرقام بطاقة الراتب العشرين/);
    expect(api.puts).toHaveLength(0);

    await user.clear(number);
    await user.type(number, CARD);
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت جهة صرف الراتب.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    expect(api.puts[0]).not.toHaveProperty('foreign_account');
    expect(storedDetails(api.db, ID).payroll_card_number).toBe('12345678901234567890');
    // Masked to the last 4; the full number never reaches the screen.
    expect(screen.getByText('••••••7890')).toBeInTheDocument();
    expect(screen.queryByText('12345678901234567890')).toBeNull();
  });

  it('an account abroad needs its own fields; a Saudi IBAN there is refused with the way to put it right', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^يُصرف الراتب إلى/), 'FOREIGN_BANK_ACCOUNT');
    expect(dialog.getByLabelText(/^رمز السويفت للبنك في الخارج/)).toBeInTheDocument();
    expect(dialog.getByLabelText(/^البنك وفرعه في الخارج/)).toHaveAccessibleDescription(/لا تكتب هنا رقم حساب أو هوية/);
    const account = dialog.getByLabelText(/^رقم الحساب في الخارج/);
    await user.type(account, 'SA4420000001234567891234');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(account).toHaveAccessibleDescription(/هذا آيبان سعودي/);
    await user.clear(account);
    await user.type(account, FOREIGN_IBAN);
    await user.type(dialog.getByLabelText(/^رمز السويفت/), 'WESTGB2L');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت جهة صرف الراتب.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: FOREIGN_IBAN, foreign_bank_bic: 'WESTGB2L' });
    expect(api.puts[0]).not.toHaveProperty('payroll_card_number');
  });

  it('cash without the company exemption: the server refusal (409) under the choice', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    const choice = dialog.getByLabelText(/^يُصرف الراتب إلى/);
    await user.selectOptions(choice, 'CASH');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText(/الصرف النقدي يحتاج إعفاءً مسجّلًا للشركة/)).toBeInTheDocument();
    expect(storedDetails(api.db, ID).salary_destination).toBe('BANK_ACCOUNT_KSA');

    payrollDetailsMock(api.db).cashExempt = true;
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText(/يُصرف له نقدًا: لا يدخل ملف البنك/)).toBeInTheDocument();
  });

  it('keeps the GOSI facts on a full replace, and says what is missing for the bank file', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', gosi_prior_periods: true, gosi_registered_wage: 700000, gosi_registered_wage_on: '2026-10-01' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    expect(await screen.findByText(/رقم حساب هذه الطريقة ناقص/)).toBeInTheDocument();
    expect(screen.getByText('له مدد في التأمينات قبل ذلك')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تعديل بيانات التأمينات' }));
    let dialog = within(await screen.findByRole('dialog'));
    // Only the whole wage is on file (before the split): said, and kept while no part is entered.
    expect(dialog.getByText(/^المسجل هنا مجموع الأجر فقط/)).toBeInTheDocument();
    // Emptying its date would remove it on save: said in place of the note, then the date is put back.
    const date = dialog.getByLabelText(/^تاريخ التأكد من الأجر المسجل/);
    await user.clear(date);
    expect(document.querySelector('[data-legacy-drop]')).toHaveTextContent(/^عند الحفظ يُحذف مجموع الأجر المسجل/);
    expect(dialog.queryByText(/^المسجل هنا مجموع الأجر فقط/)).toBeNull();
    await user.type(date, '2026-10-01');
    expect(document.querySelector('[data-legacy-drop]')).toBeNull();
    await user.click(dialog.getAllByRole('button', { name: 'إلغاء' }).at(-1)!);
    await user.click(screen.getByRole('button', { name: 'تعديل جهة الصرف' }));
    dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^رقم بطاقة الراتب/), CARD);
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت جهة صرف الراتب.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ gosi_prior_periods: true, gosi_registered_wage: 700000, gosi_registered_wage_on: '2026-10-01' });
  });

  it('never puts the numbers in the browser storage', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    localStorage.clear();
    sessionStorage.clear();
    renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: READER });
    expect(await screen.findByText('••••••7890')).toBeInTheDocument();
    const stored = [...Object.values(localStorage), ...Object.values(sessionStorage)].join('|');
    expect(stored).not.toContain('12345678901234567890');
  });

  it('saving the GOSI wage alone keeps the card number on file; the form never shows it', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل بيانات التأمينات' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.queryByLabelText(/^رقم بطاقة الراتب/)).toBeNull();
    await user.type(dialog.getByLabelText(/^الأجر الأساسي المسجل في التأمينات/), '5000');
    await user.type(dialog.getByLabelText(/^بدل السكن المسجل في التأمينات/), '1000');
    await user.type(dialog.getByLabelText(/^تاريخ التأكد من الأجر المسجل/), '2026-11-01');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت بيانات التأمينات.')).toBeInTheDocument();
    // The number is left out (never null, which would clear it): the server keeps the one on file.
    expect(api.puts[0]).toMatchObject({ gosi_registered_basic: 500000, gosi_registered_housing: 100000 });
    expect(api.puts[0]).not.toHaveProperty('payroll_card_number');
    expect(storedDetails(api.db, ID).payroll_card_number).toBe('12345678901234567890');
    expect(storedDetails(api.db, ID).gosi_registered_wage).toBe(600000);
  });

  it('warns that moving off the card removes its number, and keeps the IBAN link out of the dialog', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.queryByText('عند الحفظ يُحذف رقم بطاقة الراتب المسجّل.')).toBeNull();
    await user.selectOptions(dialog.getByLabelText(/^يُصرف الراتب إلى/), 'BANK_ACCOUNT_KSA');
    expect(dialog.getByText('عند الحفظ يُحذف رقم بطاقة الراتب المسجّل.')).toBeInTheDocument();
    expect(dialog.getByText(/يُغيَّر الآيبان من بيانات الموظف، بعد حفظ هذه النافذة أو إغلاقها/)).toBeInTheDocument();
    expect(dialog.queryByRole('link', { name: 'غيّر الآيبان' })).toBeNull();
  });

  it('offers the IBAN change next to the masked IBAN to a writer', async () => {
    const api = setup();
    renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    expect(await screen.findByRole('link', { name: 'غيّر الآيبان' })).toBeInTheDocument();
  });

  it('says so when the number was removed since the read (reveal answers null)', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    const gone: RequestHandler = http.post('*/v1/people/employees/:id/payroll-details/reveal', () =>
      HttpResponse.json({ employee_id: ID, field: 'PAYROLL_CARD_NUMBER', value: null }),
    );
    const client = createMockApiClient([gone, ...createPeopleHandlers(api.db)]);
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, {
      client,
      permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollDetailsReveal]),
    });
    const button = await screen.findByRole('button', { name: 'اعرض الرقم كاملًا' });
    await user.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('لم يعد هذا الرقم مسجّلًا. حدّث الصفحة.');
    expect(button).not.toBeDisabled();
  });
});

/** A wage on file with its parts. */
const WAGE = { gosi_registered_basic: 500000, gosi_registered_housing: 80000, gosi_registered_wage: 580000, gosi_registered_wage_on: '2026-01-01' };

describe('his facts at the social insurance (T-0291)', () => {
  const edit = async (user: ReturnType<typeof renderScreen>['user']) => {
    await user.click(await screen.findByRole('button', { name: 'تعديل بيانات التأمينات' }));
    return within(await screen.findByRole('dialog'));
  };
  const save = (dialog: ReturnType<typeof within>) => dialog.getByRole('button', { name: 'حفظ' });

  it('sends only the facts that changed, with their reason; what was not touched is left out', () => {
    const on = { ...READ, gosi_registered: true, gosi_number_masked: '*****6789', gosi_registered_on: '2024-01-01', gosi_case: 'ACTIVE' as const, gosi_prior_periods: true };
    const same = toDetailsInput(detailsValues(on), on);
    for (const field of ['gosi_registered', 'gosi_number', 'gosi_registered_on', 'gosi_case', 'gosi_change_reason']) expect(same).not.toHaveProperty(field);
    // Left out, this one would be cleared by the server.
    expect(same.gosi_prior_periods).toBe(true);
    expect(toDetailsInput({ ...detailsValues(on), gosi_number: '12 345', gosi_change_reason: ' صُحّح ' }, on)).toMatchObject({ gosi_number: '12345', gosi_change_reason: 'صُحّح' });
    // Not registered: the number and the date typed before the choice are not sent.
    const off = toDetailsInput({ ...detailsValues(on), gosi_registered: 'NO', gosi_number: '12345', gosi_registered_on: '', gosi_change_reason: 'x' }, on);
    expect(off).toMatchObject({ gosi_registered: false });
    expect(off).not.toHaveProperty('gosi_number');
    expect(off).not.toHaveProperty('gosi_registered_on');
  });

  it.each([
    [{ gosi_registered: 'YES', gosi_number: '12a' }, 'gosi_number', 'people:payrollDetails.error.gosiNumber'],
    [{ gosi_registered: 'YES', gosi_number: '1234567890123456' }, 'gosi_number', 'people:payrollDetails.error.gosiNumber'],
    [{ gosi_registered: 'YES', gosi_registered_on: '2999-01-01' }, 'gosi_registered_on', 'people:payrollDetails.error.IN_FUTURE'],
    [{ gosi_registered: 'NO' }, 'gosi_change_reason', 'people:payrollDetails.error.reason'],
    [{ gosi_prior_periods: 'YES' }, 'gosi_change_reason', 'people:payrollDetails.error.reason'],
    [{ gosi_case: 'PENSIONER', gosi_change_reason: 'x'.repeat(501) }, 'gosi_change_reason', 'people:payrollDetails.error.reasonLong'],
  ] as const)('%o is refused at %s', (over, field, key) => {
    expect(validateDetails(values(over as Partial<DetailsValues>), READ)[field]).toBe(key);
  });

  it('a refusal of the other form is not put at a field nobody sees', () => {
    expect(detailsServerErrors([{ field: 'foreign_account', code: 'INVALID_FORMAT' }, { field: 'gosi_change_reason', code: 'TOO_LONG' }], 'insurance')).toEqual({
      gosi_change_reason: 'people:payrollDetails.error.reasonLong',
    });
  });

  it('nothing recorded: says what is assumed; records a registration with its reason', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    expect(await screen.findByText(/لم يُحدَّد هل هو مسجل في التأمينات، فتُحسب له كأنه مسجل/)).toBeInTheDocument();
    const dialog = await edit(user);
    expect(dialog.queryByLabelText(/^سبب التغيير/)).toBeNull();
    expect(dialog.queryByLabelText(/^رقمه في التأمينات/)).toBeNull();
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'YES');
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'BEGINNING');
    await user.type(dialog.getByLabelText(/^رقمه في التأمينات/), '123 456 789');
    await user.type(dialog.getByLabelText(/^تاريخ التسجيل/), '2025-02-01');
    await user.click(save(dialog));
    expect(dialog.getByLabelText(/^سبب التغيير/)).toHaveAccessibleDescription(/اكتب سبب التغيير/);
    expect(api.puts).toHaveLength(0);
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'من شهادة التأمينات');
    await user.click(save(dialog));
    expect(await screen.findByText(/إن كان راتبه محسوبًا في مسير مفتوح فأعد حساب المسير/)).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ gosi_registered: true, gosi_number: '123456789', gosi_registered_on: '2025-02-01', gosi_change_reason: 'من شهادة التأمينات', gosi_prior_periods: null });
    expect(api.puts[0]).not.toHaveProperty('gosi_case');
    expect(screen.getByText('••••••6789')).toBeInTheDocument();
    expect(screen.queryByText('123456789')).toBeNull();
    expect(screen.getByText('من شهادة التأمينات')).toBeInTheDocument();
    // Registered, and still not known under which law.
    expect(screen.getByText(/لم يُحدَّد هل كانت له مدد قبل 3 يوليو 2024/)).toBeInTheDocument();
  });

  it('not registered: says what it does to the pay and no more, and keeps the number on file', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true, gosi_number: '123456789', gosi_prior_periods: true });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    const choice = dialog.getByLabelText(/^التسجيل في التأمينات/);
    await user.selectOptions(choice, 'NO');
    expect(choice).toHaveAccessibleDescription(/ولا يقول هل يجب تسجيله/);
    expect(dialog.queryByLabelText(/^رقمه في التأمينات/)).toBeNull();
    expect(dialog.queryByLabelText(/^حالته في التأمينات/)).toBeNull();
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'BEGINNING');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'لم يُسجَّل بعد');
    await user.click(save(dialog));
    expect(await screen.findByText(/لا تُحسب حصة عليه ولا على المنشأة/)).toBeInTheDocument();
    expect(storedDetails(api.db, ID)).toMatchObject({ gosi_registered: false, gosi_number: '123456789', gosi_prior_periods: true });
  });

  it('somebody who is not Saudi is asked neither about prior periods nor about a pension; what is on file stays', async () => {
    const api = setup();
    const other = employeeId(1);
    api.db.employees.find((one) => one.id === other)!.nationality = 'EGY';
    setDetails(api.db, other, { gosi_prior_periods: false });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={other} saudi={false} />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    expect(screen.queryByText('مدد في التأمينات قبل 3 يوليو 2024')).toBeNull();
    expect(dialog.queryByLabelText(/^حالته في التأمينات/)).toBeNull();
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'YES');
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'BEGINNING');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'سُجّل');
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ gosi_prior_periods: false });
    expect(screen.queryByText(/لم يُحدَّد/)).toBeNull();
  });

  it('shows the whole GOSI number to who may see it', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true, gosi_number: '123456789' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollDetailsReveal]) });
    const part = within((await screen.findByText('رقمه في التأمينات')).closest('section')!);
    await user.click(part.getByRole('button', { name: 'اعرض الرقم كاملًا' }));
    expect(await part.findByText('123456789')).toBeInTheDocument();
  });

  it('keeps what somebody else saved meanwhile, and saves nothing when his registration was changed', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    let dialog = await edit(user);
    setDetails(api.db, ID, { gosi_prior_periods: true });
    await user.selectOptions(dialog.getByLabelText(/^حالته في التأمينات/), 'PENSIONER');
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'BEGINNING');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'تقاعد');
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(storedDetails(api.db, ID)).toMatchObject({ gosi_prior_periods: true, gosi_case: 'PENSIONER' });

    dialog = await edit(user);
    setDetails(api.db, ID, { gosi_registered: false });
    await user.type(dialog.getByLabelText(/^رقمه في التأمينات/), '123');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'الرقم');
    await user.click(save(dialog));
    expect(await dialog.findByText(/^لم يُحفظ شيء: غيّر شخص آخر/)).toBeInTheDocument();
    expect(api.puts).toHaveLength(1);
  });

  it.each([
    // part, typed here, opened, on file now, refused
    ['registration: his own change', 'insurance', { gosi_registered: 'YES' }, {}, { gosi_registered: true }, false],
    ['registration: another one', 'insurance', { gosi_registered: 'YES' }, {}, { gosi_registered: false }, true],
    ['prior periods: another answer', 'insurance', { gosi_prior_periods: 'YES' }, {}, { gosi_prior_periods: false }, true],
    ['prior periods: not touched here', 'insurance', { gosi_case: 'ACTIVE' }, {}, { gosi_prior_periods: false }, false],
    ['a removed number that is a new one', 'insurance', { gosi_registered: 'YES', clear_gosi_number: true }, { gosi_registered: true, gosi_number_masked: '**1111' }, { gosi_registered: true, gosi_number_masked: '**2222' }, true],
    ['a wage part: another wage', 'insurance', { gosi_registered_housing: '900' }, WAGE, { ...WAGE, gosi_registered_basic: 600000 }, true],
    ['a wage part: only its day moved', 'insurance', { gosi_registered_housing: '900' }, WAGE, { ...WAGE, gosi_registered_wage_on: '2026-05-01' }, true],
    ['the wage not touched here', 'insurance', { gosi_case: 'ACTIVE' }, WAGE, { ...WAGE, gosi_registered_basic: 600000 }, false],
    ['a card number, and the destination moved', 'destination', { payroll_card_number: CARD }, { salary_destination: 'PAYROLL_CARD' }, { salary_destination: 'CASH' }, true],
    ['the same destination with another number', 'destination', { salary_destination: 'PAYROLL_CARD', payroll_card_number: CARD }, {}, { salary_destination: 'PAYROLL_CARD', payroll_card_number_masked: `${'*'.repeat(16)}1111` }, true],
  ] as const)('%s', (_, part, typed, opened, now, refused) => {
    const before = { ...READ, ...opened } as PayrollDetails;
    const fresh = { ...READ, ...now } as PayrollDetails;
    expect(isOvertaken({ ...detailsValues(before), ...typed } as DetailsValues, before, fresh, part)).toBe(refused);
  });

  it('the registered wage is taken whole: a wage nobody entered is never saved', () => {
    const opened = { ...READ, ...WAGE };
    const now = { ...opened, gosi_registered_basic: 600000, gosi_registered_wage_on: '2026-05-01', gosi_case: 'PENSIONER' as const };
    expect(overFresh({ ...detailsValues(opened), gosi_registered_housing: '900' }, opened, now)).toMatchObject({ gosi_registered_basic: '5000', gosi_registered_housing: '900', gosi_registered_wage_on: '2026-01-01', gosi_case: 'PENSIONER' });
    expect(overFresh(detailsValues(opened), opened, now)).toMatchObject({ gosi_registered_basic: '6000', gosi_registered_wage_on: '2026-05-01' });
  });

  it('a number that looks like the one before does not prove that it was saved; its reason does', () => {
    const card = { ...READ, salary_destination: 'PAYROLL_CARD' as const, payroll_card_number_masked: `${'*'.repeat(16)}7890` };
    expect(isOnFile({ ...detailsValues(card), payroll_card_number: CARD }, card, card, 'destination')).toBe(false);
    const gosi = { ...READ, gosi_registered: true, gosi_number_masked: '***' };
    const typed = { ...detailsValues(gosi), gosi_number: '123', gosi_change_reason: 'صُحّح' };
    expect(isOnFile(typed, gosi, gosi, 'insurance')).toBe(false);
    expect(isOnFile(typed, gosi, { ...gosi, gosi_change_reason: 'صُحّح' }, 'insurance')).toBe(true);
  });

  it('of a short number no digit is named', async () => {
    expect([lastFour('***'), lastFour('*6789')]).toEqual([null, '6789']);
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true, gosi_number: '123' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    expect(await screen.findByText('رقم مخفي')).toBeInTheDocument();
    const dialog = await edit(user);
    expect(dialog.getByLabelText(/^رقمه في التأمينات/)).toHaveAccessibleDescription('اتركه فارغًا ليبقى الرقم المسجّل.');
    expect(dialog.getByLabelText('احذف رقمه المسجّل في التأمينات عند الحفظ')).toBeInTheDocument();
    expect(dialog.queryByText(/ينتهي بـ/)).toBeNull();
  });

  /** The server saves, or not, and the answer never comes; `reads` = how many reads after it fail as well. */
  function losing(saves: boolean, reads = 0) {
    const api = setup();
    let lose = true;
    let failing = 0;
    const handlers = createPeopleHandlers(api.db);
    const client = createMockApiClient([
      http.put('*/v1/people/employees/:id/payroll-details', async ({ request }) => {
        api.puts.push(await request.clone().json());
        if (!lose) return undefined;
        lose = false;
        failing = reads;
        if (saves) await createMockApiClient(handlers).PUT('/v1/people/employees/{employee_id}/payroll-details', { params: { path: { employee_id: ID } }, body: (await request.clone().json()) as PayrollDetailsInput });
        return HttpResponse.error();
      }),
      http.get('*/v1/people/employees/:id/payroll-details', () => (failing-- > 0 ? HttpResponse.error() : undefined)),
      ...handlers,
    ]);
    return { ...api, client };
  }
  const notRegistered = async (api: { client: ReturnType<typeof setup>['client'] }) => {
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'NO');
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'BEGINNING');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'لم يُسجَّل');
    await user.click(save(dialog));
    return { user, dialog };
  };

  it('a lost answer of a save that is on file: says that it was saved', async () => {
    const api = losing(true);
    await notRegistered(api);
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.puts).toHaveLength(1);
  });

  it('a lost answer that cannot be looked up: may have been saved; the next press finds his own save and sends nothing', async () => {
    const api = losing(true, 1);
    const { user, dialog } = await notRegistered(api);
    expect(await dialog.findByText(/^لم يصل رد، وقد تكون بياناته حُفظت/)).toBeInTheDocument();
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(api.puts).toHaveLength(1);
  });

  it('after a lost answer something else typed goes over his own save', async () => {
    const api = losing(true, 1);
    const { user, dialog } = await notRegistered(api);
    await dialog.findByText(/^لم يصل رد/);
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'UNKNOWN');
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(api.puts).toHaveLength(2);
    expect(storedDetails(api.db, ID).gosi_registered).toBeNull();
  });

  it('a lost save that did not arrive is sent again; closed instead, the page reads what is on file', async () => {
    const api = losing(false);
    const { user, dialog } = await notRegistered(api);
    await dialog.findByText(/^لم يصل رد/);
    setDetails(api.db, ID, { gosi_registered: true });
    await user.click(save(dialog));
    expect(await dialog.findByText(/^لم يُحفظ شيء الآن، ولا نعرف هل حُفظت محاولتك السابقة/)).toBeInTheDocument();
    expect(api.puts).toHaveLength(1);
    await user.click(dialog.getAllByRole('button', { name: 'إلغاء' })[0]!);
    expect(await screen.findByText('مسجل')).toBeInTheDocument();
  });

  it('a card number typed while somebody moved his salary elsewhere is not dropped in silence', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '11112222333344445555' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تعديل جهة الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^رقم بطاقة الراتب/), CARD);
    setDetails(api.db, ID, { salary_destination: 'BANK_ACCOUNT_KSA', payroll_card_number: null });
    await user.click(save(dialog));
    expect(await dialog.findByText(/^لم يُحفظ شيء: غيّر شخص آخر/)).toBeInTheDocument();
    expect(api.puts).toHaveLength(0);
  });

  it('not registered: what is kept of him is not listed as if it counted', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: false, gosi_number: '123456789', gosi_change_reason: 'لم يُسجَّل' });
    renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: READER });
    expect(await screen.findByText('غير مسجل')).toBeInTheDocument();
    expect(screen.queryByText('رقمه في التأمينات')).toBeNull();
    expect(screen.getByText('لم يُسجَّل')).toBeInTheDocument();
    expect(screen.getByText(/قد يؤخر نقص التسجيل صرف راتبه/)).toBeInTheDocument();
  });

  it('while a run that pays him is worked on: says that nothing was saved', async () => {
    const api = setup();
    payrollDetailsMock(api.db).payrollBusy = true;
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    await user.selectOptions(dialog.getByLabelText(/^مدد في التأمينات/), 'NO');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'سألناه');
    await user.click(save(dialog));
    expect(await dialog.findByText(/^لم يُحفظ شيء: يُعالَج الآن مسير/)).toBeInTheDocument();
    expect(storedDetails(api.db, ID).gosi_prior_periods).toBeNull();
  });

  const month = async (user: ReturnType<typeof renderScreen>['user'], dialog: ReturnType<typeof within>, value: string) => {
    await user.selectOptions(dialog.getByLabelText(/^يسري من/), 'MONTH');
    await user.type(dialog.getByLabelText(/^الشهر/), value);
  };

  it('another registration asks from when; the months before it keep theirs, and the page says what holds today', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true, gosi_prior_periods: true });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'NO');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'استقال');
    await user.click(save(dialog));
    expect(dialog.getByLabelText(/^يسري من/)).toHaveAccessibleDescription(/حدّد من متى يسري/);
    expect(api.puts).toHaveLength(0);
    await month(user, dialog, '2999-03');
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ gosi_registered: false, gosi_applies_from: '2999-03-01' });
    expect(api.puts[0]).not.toHaveProperty('gosi_later_facts');
    // It lies ahead: today he is still registered, and a share is calculated.
    const lines = within(screen.getByRole('list', { name: 'التسجيل والحالة بحسب الأشهر' })).getAllByRole('listitem');
    expect(lines.map((line) => line.textContent)).toEqual([expect.stringMatching(/^من البداية: .*يسري اليوم/), expect.stringMatching(/^من مارس 2999: /)]);
    expect(screen.queryByText(/لا تُحسب حصة عليه ولا على المنشأة/)).toBeNull();
  });

  it('corrects the date alone, with its reason, and names the locked months that stay as they were paid', async () => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: false, gosi_applies_from: '2026-03-01' });
    payrollDetailsMock(api.db).lockedMonths = [{ run_id: 'run-1', month: '2026-01' }, { run_id: 'run-2', month: '2026-02' }];
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, {
      client: api.client,
      permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]),
    });
    expect(await screen.findByText(/^قبل مارس 2026/)).toBeInTheDocument();
    const dialog = await edit(user);
    expect(dialog.queryByLabelText(/^سبب التغيير/)).toBeNull();
    await month(user, dialog, '2026-02');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'التاريخ الصحيح');
    await user.click(save(dialog));
    expect(await screen.findByRole('link', { name: 'صحّح قسيمة فبراير 2026' })).toHaveAttribute('href', `/payroll/runs/run-2/payslips/${ID}/correct`);
    expect(screen.queryByText(/يناير 2026/)).toBeNull();
    expect(api.puts[0]).toMatchObject({ gosi_applies_from: '2026-02-01', gosi_change_reason: 'التاريخ الصحيح' });
    expect(api.puts[0]).not.toHaveProperty('gosi_registered');
  });

  it.each(['KEEP', 'DROP'] as const)('facts that begin later are never lost in silence: %s', async (choice) => {
    const api = setup();
    setDetails(api.db, ID, { gosi_registered: true, gosi_applies_from: '2026-05-01' });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'NO');
    await month(user, dialog, '2026-02');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'لم يُسجَّل قبلها');
    await user.click(save(dialog));
    expect(await dialog.findByText(/^من مايو 2026: مسجل/)).toBeInTheDocument();
    expect(storedDetails(api.db, ID).gosi_applies_from).toBe('2026-05-01');
    expect(dialog.getByRole('radio', { name: /^أبقها/ })).toBeChecked();
    // Another month is another question.
    await user.clear(dialog.getByLabelText(/^الشهر/));
    expect(dialog.queryByRole('radio')).toBeNull();
    await user.type(dialog.getByLabelText(/^الشهر/), '2026-03');
    await user.click(save(dialog));
    if (choice === 'DROP') await user.click(await dialog.findByRole('radio', { name: /^احذفها/ }));
    else await dialog.findByRole('radio', { name: /^أبقها/ });
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظت بيانات التأمينات/)).toBeInTheDocument();
    expect(api.puts.at(-1)).toMatchObject({ gosi_later_facts: choice, gosi_applies_from: '2026-03-01' });
    expect(storedDetails(api.db, ID)).toMatchObject({ gosi_registered: choice === 'KEEP', gosi_earlier: choice === 'KEEP' ? [{ applies_from: '2026-03-01', gosi_registered: false }] : [] });
  });

  it('taken off the register with nothing recorded before: nobody chooses the day for him', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    expect(dialog.queryByLabelText(/^يسري من/)).toBeNull();
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'NO');
    const from = dialog.getByLabelText(/^يسري من/);
    expect(from).toHaveDisplayValue('اختر من متى');
    await user.type(dialog.getByLabelText(/^سبب التغيير/), 'انتهى اشتراكه');
    await user.click(save(dialog));
    expect(from).toHaveAccessibleDescription(/حدّد من متى يسري/);
    expect(api.puts).toHaveLength(0);
  });

  it('says what the day does: a date corrected alone moves the facts, and locked months stay (B1 of #1118)', async () => {
    const recorded = { ...READ, gosi_registered: false, gosi_timeline: [{ applies_from: null, gosi_registered: false, gosi_case: null, holds_today: true }] };
    const typed = detailsValues(recorded);
    expect(fromHint(typed, recorded)).toBe('RECORDED');
    expect(fromHint({ ...typed, gosi_from: 'MONTH' }, recorded)).toBe('MOVED');
    expect(fromHint({ ...typed, gosi_registered: 'YES' }, recorded)).toBe('CHOOSE');
    expect(fromHint({ ...typed, gosi_registered: 'YES', gosi_from: 'MONTH' }, recorded)).toBe('MONTH');

    const api = setup();
    setDetails(api.db, ID, { gosi_registered: false });
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} saudi />, { client: api.client, permissions: WRITER });
    const dialog = await edit(user);
    const from = dialog.getByLabelText(/^يسري من/);
    await user.selectOptions(from, 'MONTH');
    expect(from).toHaveAccessibleDescription(/فالأشهر بين التاريخين تُحسب بما سُجّل قبله، وإن لم يُسجَّل قبله شيء فتُحسب كأنه مسجل/);
    expect(from).not.toHaveAccessibleDescription(/وما قبله يبقى كما كان/);
    await user.selectOptions(dialog.getByLabelText(/^التسجيل في التأمينات/), 'YES');
    expect(from).toHaveAccessibleDescription(/وما قبله يبقى كما كان/);
    await user.selectOptions(from, 'BEGINNING');
    expect(from).toHaveAccessibleDescription(/كل شهر غير مقفل.*لا يتغير ما لم يُصحَّح أو يُعَد فتحه.*فيسري حتى تبدأ/);
  });

  it('after a lost answer, facts kept before later ones are found on file', () => {
    const entry = (applies_from: string | null, gosi_registered: boolean) => ({ applies_from, gosi_registered, gosi_case: null, holds_today: false });
    const opened = { ...READ, gosi_registered: true, gosi_applies_from: '2026-05-01', gosi_timeline: [entry('2026-05-01', true)] };
    const typed: DetailsValues = { ...detailsValues(opened), gosi_registered: 'NO', gosi_from: 'MONTH', gosi_from_month: '2026-02', gosi_later_facts: 'KEEP', gosi_change_reason: 'سبب' };
    const now = { ...opened, gosi_change_reason: 'سبب', gosi_timeline: [entry('2026-02-01', false), entry('2026-05-01', true)] };
    expect(isOnFile(typed, opened, now, 'insurance')).toBe(true);
    expect(isOnFile({ ...typed, gosi_later_facts: 'DROP' }, opened, now, 'insurance')).toBe(false);
    expect(isOnFile(typed, opened, { ...opened, gosi_change_reason: 'سبب' }, 'insurance')).toBe(false);
    expect(isOvertaken(typed, opened, { ...now, gosi_timeline: [entry('2026-04-01', false), entry('2026-05-01', true)] }, 'insurance')).toBe(true);
    expect(isOvertaken(typed, opened, opened, 'insurance')).toBe(false);
  });
});
