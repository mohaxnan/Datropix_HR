import { screen, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { payrollDetailsMock, setDetails, storedDetails } from '@/mocks/payrollDetailsMock';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollDetailsSection } from './PayrollDetailsSection';
import { type DetailsValues, accountGap, detailsServerErrors, toDetailsInput, validateDetails } from './payrollDetailsModel';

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

const values = (over: Partial<DetailsValues> = {}): DetailsValues => ({
  salary_destination: 'BANK_ACCOUNT_KSA',
  payroll_card_number: '',
  foreign_account: '',
  foreign_bank_bic: '',
  foreign_bank_name: '',
  gosi_prior_periods: 'DERIVE',
  gosi_registered_wage: '',
  gosi_registered_wage_on: '',
  ...over,
});

beforeEach(() => window.history.replaceState(null, '', '/people/employees/x'));

describe('payroll details form rules (as people::payroll_details)', () => {
  it('sends only the account of the chosen destination, numbers compacted, empty as null', () => {
    const input = toDetailsInput(values({ salary_destination: 'PAYROLL_CARD', payroll_card_number: CARD, foreign_account: FOREIGN_IBAN }));
    expect(input).toEqual({
      salary_destination: 'PAYROLL_CARD',
      payroll_card_number: '12345678901234567890',
      foreign_account: null,
      foreign_bank_bic: null,
      foreign_bank_name: null,
      gosi_prior_periods: null,
      gosi_registered_wage: null,
      gosi_registered_wage_on: null,
    });
    expect(toDetailsInput(values({ gosi_prior_periods: 'NO', gosi_registered_wage: '9,000.50', gosi_registered_wage_on: '2026-11-01' }))).toMatchObject({
      gosi_prior_periods: false,
      gosi_registered_wage: 900050,
      gosi_registered_wage_on: '2026-11-01',
    });
  });

  it.each([
    [{ salary_destination: 'PAYROLL_CARD', payroll_card_number: '1234' }, 'payroll_card_number', 'people:payrollDetails.error.card'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: 'GB00WEST12345698765432' }, 'foreign_account', 'people:payrollDetails.error.foreignAccount'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: 'SA4420000001234567891234' }, 'foreign_account', 'people:payrollDetails.error.SAUDI_IBAN'],
    [{ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_bank_bic: 'ABC' }, 'foreign_bank_bic', 'people:payrollDetails.error.bic'],
    [{ gosi_registered_wage: '5000' }, 'gosi_registered_wage_on', 'people:payrollDetails.error.BOTH_OR_NONE'],
    [{ gosi_registered_wage_on: '2026-11-01' }, 'gosi_registered_wage', 'people:payrollDetails.error.BOTH_OR_NONE'],
  ] as const)('%o → %s', (over, field, key) => {
    expect(validateDetails(values(over as Partial<DetailsValues>))[field]).toBe(key);
  });

  it('accepts a foreign IBAN with good check digits, a plain foreign account and an 11-character BIC', () => {
    expect(validateDetails(values({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: FOREIGN_IBAN, foreign_bank_bic: 'westgb2lxxx' }))).toEqual({});
    expect(validateDetails(values({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: '000123456789' }))).toEqual({});
  });

  it('maps server refusals to the fields', () => {
    expect(
      detailsServerErrors([
        { field: 'salary_destination', code: 'CASH_NOT_EXEMPT' },
        { field: 'payroll_card_number', code: 'INVALID_FORMAT' },
        { field: 'nothing_here', code: 'INVALID_FORMAT' },
      ]),
    ).toEqual({ salary_destination: 'people:payrollDetails.error.CASH_NOT_EXEMPT', payroll_card_number: 'people:payrollDetails.error.card' });
  });

  it('says what the payroll reads as missing', () => {
    const base = { employee_id: ID, has_iban: false, payroll_card_number: null, foreign_account: null, foreign_bank_bic: null, foreign_bank_name: null, gosi_prior_periods: null, gosi_registered_wage: null, gosi_registered_wage_on: null };
    expect(accountGap({ ...base, salary_destination: 'BANK_ACCOUNT_KSA', account_complete: false })).toBe('noIban');
    expect(accountGap({ ...base, salary_destination: 'PAYROLL_CARD', account_complete: false })).toBe('missingAccount');
    expect(accountGap({ ...base, salary_destination: 'CASH', account_complete: false })).toBe('cash');
    expect(accountGap({ ...base, salary_destination: 'PAYROLL_CARD', account_complete: true })).toBeNull();
  });
});

describe('where the salary goes, in the employee file (T-0244 S8)', () => {
  it('shows a bank account in the Kingdom by default, and the IBAN only as "on file"', async () => {
    const api = setup();
    renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: READER });
    expect(await screen.findByText('حساب بنكي في المملكة')).toBeInTheDocument();
    expect(screen.getByText('مسجّل')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تغيير' })).toBeNull();
  });

  it('changes to a payroll card: checks the 20 digits first, then saves only that number', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تغيير' }));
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
    expect(await screen.findByText('حُفظت.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890', foreign_account: null });
    expect(storedDetails(api.db, ID).payroll_card_number).toBe('12345678901234567890');
    // Shown as the server sends it.
    expect(screen.getByText('12345678901234567890')).toBeInTheDocument();
  });

  it('an account abroad needs its own fields; a Saudi IBAN there is refused with the way to put it right', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تغيير' }));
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
    expect(await screen.findByText('حُفظت.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: FOREIGN_IBAN, foreign_bank_bic: 'WESTGB2L', payroll_card_number: null });
  });

  it('cash without the company exemption: the server refusal (409) under the choice', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'تغيير' }));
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
    const { user } = renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: WRITER });
    expect(await screen.findByText(/رقم حساب هذه الطريقة ناقص/)).toBeInTheDocument();
    expect(screen.getByText('له مدد في التأمينات قبل ذلك')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تغيير' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByLabelText(/^الأجر المسجل في التأمينات/)).toHaveValue('7000');
    await user.type(dialog.getByLabelText(/^رقم بطاقة الراتب/), CARD);
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت.')).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ gosi_prior_periods: true, gosi_registered_wage: 700000, gosi_registered_wage_on: '2026-10-01' });
  });

  it('never puts the numbers in the browser storage', async () => {
    const api = setup();
    setDetails(api.db, ID, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    localStorage.clear();
    sessionStorage.clear();
    renderScreen(<PayrollDetailsSection employeeId={ID} />, { client: api.client, permissions: READER });
    expect(await screen.findByText('12345678901234567890')).toBeInTheDocument();
    const stored = [...Object.values(localStorage), ...Object.values(sessionStorage)].join('|');
    expect(stored).not.toContain('12345678901234567890');
  });
});
