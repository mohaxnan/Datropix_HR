import { addDays } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createReviewDb, seedContractReviews } from '@/mocks/contractReviewHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salariesOf } from '@/mocks/salaryChangeMock';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { ContractReviewsPage } from './ContractReviewsPage';

vi.setConfig({ testTimeout: 20_000 });

const TODAY = '2026-12-26';
const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.eosExitManage]);
const NO_EXIT_RIGHT = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);

function mockApi(extra: RequestHandler[] = []) {
  const db = createPeopleDb({ count: 16, today: TODAY });
  const reviews = createReviewDb();
  seedContractReviews(db, reviews);
  db.reviews = reviews;
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: employeeId(0) }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(db)]);
  return { client, db, reviews };
}

function refusal(status: number, code: string, details: Array<{ field: string; code: string }>) {
  return HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });
}

const card = (name: RegExp) => screen.getByRole('heading', { level: 2, name }).closest('li')!;

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('contract and probation decisions: the list', () => {
  it('puts the dates that passed on top with what the law makes of them, then the soonest', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    const list = await screen.findByRole('list', { name: 'Decisions due' });
    const names = within(list)
      .getAllByRole('heading', { level: 2 })
      .map((heading) => heading.textContent?.replace(/\s*E\d+$/, ''));
    expect(names).toEqual([
      'Fahad Altajribi',
      'Ahmad Alnamuthaji',
      'Khalid Almithali',
      'Noura Almithali',
      'Lina Almithali',
      'Majed Altajribi',
      'Noura Alnamuthaji',
    ]);

    const fahad = card(/^Fahad Altajribi/);
    expect(within(fahad).getByText('Passed 10 days ago')).toBeInTheDocument();
    expect(within(fahad).getByText(/counts as renewed; a non-Saudi's contract never becomes open-ended/)).toBeInTheDocument();
    expect(within(card(/^Khalid Almithali/)).getByText(/the contract is now open-ended \(Labor Law Art\. 55\)/)).toBeInTheDocument();
    expect(within(card(/^Ahmad Alnamuthaji/)).getByText(/By law the person is no longer in probation/)).toBeInTheDocument();
    expect(within(card(/^Ahmad Alnamuthaji/)).getByText(/The system recorded nothing; a person decides\./)).toBeInTheDocument();

    const noura = card(/^Noura Almithali/);
    expect(within(noura).getByText('In 15 days')).toBeInTheDocument();
    expect(within(noura).getByText(/^Moved 1 day later/)).toBeInTheDocument();
    expect(within(noura).getByText(/Sick leave/)).toBeInTheDocument();
    expect(within(card(/^Lina Almithali/)).getByText('Confirm after probation')).toBeInTheDocument(); // the opinion recorded
    expect(within(card(/^Noura Alnamuthaji/)).getByText(/^May become open-ended/)).toBeInTheDocument();
    expect(within(card(/^Noura Almithali/)).getByRole('link', { name: 'Noura Almithali' })).toHaveAttribute(
      'href',
      `/people/employees/${employeeId(3)}?tab=contract`,
    );

    // Only the late ones.
    await user.selectOptions(screen.getByLabelText('Show'), 'LATE');
    expect(within(screen.getByRole('list', { name: 'Decisions due' })).getAllByRole('listitem')).toHaveLength(3);
  });

  it('asks the server for a longer window', async () => {
    const seen: string[] = [];
    const spy = http.get('*/v1/people/contract-reviews', ({ request }) => {
      seen.push(new URL(request.url).search);
    });
    const { client } = mockApi([spy]);
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await screen.findByRole('list', { name: 'Decisions due' });
    await user.selectOptions(screen.getByLabelText('Dates up to'), '365');
    await waitFor(() => expect(seen).toEqual(['', '?within_days=365']));
    expect(await screen.findByText(/end in the next 365 days/)).toBeInTheDocument();
  });

  it('is Arabic first', async () => {
    const { client } = mockApi();
    renderScreen(<ContractReviewsPage />, { client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: 'قرارات العقود والتجربة' })).toBeInTheDocument();
    expect(await screen.findByText('مضى منذ 10 أيام')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: /^اتخاذ القرار في/ })).toHaveLength(7);
  });

  it('shows only what the reader may do', async () => {
    const { client } = mockApi();
    const reader = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: READER });
    await screen.findByRole('list', { name: 'Decisions due' });
    expect(screen.queryByRole('button', { name: /^Decide on/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Record an opinion/ })).not.toBeInTheDocument();
    reader.unmount();

    // Without the right to open an exit case: no END, no NOT_RENEW, and it says why.
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: NO_EXIT_RIGHT });
    await screen.findByRole('list', { name: 'Decisions due' });
    expect(within(card(/^Majed Altajribi/)).getByText(/your role cannot open one/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Decide on Majed Altajribi' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Majed Altajribi' });
    expect(within(dialog).getByRole('radio', { name: /Renew the contract/ })).toBeChecked();
    expect(within(dialog).queryByRole('radio', { name: /Do not renew/ })).not.toBeInTheDocument();
  });
});

describe('contract and probation decisions: deciding', () => {
  it('confirms after probation, then offers the paper of the decision', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Lina Almithali' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Lina Almithali' });
    // One period only: no extension offered (D6, R-PR-08).
    expect(within(dialog).queryByRole('radio', { name: /Extend/ })).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByText('Choose a decision.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('radio', { name: /Confirm after probation/ }));
    expect(within(dialog).getByText(/the contract goes on as it is\. Nothing else changes\./)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Meets the job requirements.');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));

    expect(await screen.findByText(/^Recorded: Lina Almithali is confirmed\./)).toBeInTheDocument();
    expect(screen.getByText(/Do you have the paper of this decision\?/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Add the paper of the decision/ })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('heading', { level: 2, name: /^Lina Almithali/ })).not.toBeInTheDocument());
    expect(reviews.decisions).toMatchObject([{ decision: 'CONFIRM', reason: 'Meets the job requirements.', exit_case_id: null }]);
  });

  it('extends only into the period the contract named, and the contract shows the new end', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Noura Almithali' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Noura Almithali' });
    await user.click(within(dialog).getByRole('radio', { name: /Extend into the next period/ }));
    expect(within(dialog).getByText(/the next period the contract named at signing \(60 days\)\. It then ends on .+ at the earliest/)).toBeInTheDocument();
    expect(within(dialog).getByText(/All periods together stay within 180 days/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Needs more time on the new system.');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await screen.findByText(/^Recorded: the probation of Noura Almithali now ends on/)).toBeInTheDocument();
    // 150 days from the start plus the sick day: the contract's own probation end moved (R1 of the review).
    expect(db.contracts.get(employeeId(3))![0]!.probation_end_date).toBe('2027-03-11');
  });

  it('ends a contract in probation: says what is owed and that the platform step is not done here', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Noura Almithali' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Noura Almithali' });
    await user.click(within(dialog).getByRole('radio', { name: /End the contract in probation/ }));
    expect(within(dialog).getByText(/no notice period, no compensation and no end-of-service award/)).toBeInTheDocument();
    expect(within(dialog).getByText(/The system does not do it and does not tell the employee\./)).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText(/^Last working day/), { target: { value: '2027-01-11' } });
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Did not meet the job requirements.');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByText(/Ending in probation needs a last working day on or before the end of probation/)).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText(/^Last working day/), { target: { value: '' } });
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await screen.findByText(/^Recorded: the contract of Noura Almithali ends in probation\./)).toBeInTheDocument();
    expect(screen.getByText('An exit case was opened for it, as a draft. Nothing is sent to anybody.')).toBeInTheDocument();
    expect(reviews.decisions[0]).toMatchObject({ decision: 'END', last_working_day: TODAY });
    expect(reviews.openExitCases.has(employeeId(3))).toBe(true);
  });

  it('renews a non-Saudi contract as fixed term only, with the same pay unless changed (R-CT-05, R-PR-12)', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Majed Altajribi' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Majed Altajribi' });
    await user.click(within(dialog).getByRole('radio', { name: /Renew the contract/ }));
    expect(within(dialog).getByText(/Service keeps counting from the first contract \(Art\. 56\)\. There is no new probation/)).toBeInTheDocument();
    const type = within(dialog).getByLabelText(/^Contract type/);
    expect(within(type).getAllByRole('option').map((option) => option.textContent)).toEqual(['Fixed term']);
    expect(within(dialog).getByText("A non-Saudi's contract is always fixed term (Art. 37).")).toBeInTheDocument();
    expect(within(dialog).queryByLabelText(/Probation/)).not.toBeInTheDocument();
    const basic = within(dialog).getByLabelText(/^Basic salary/);
    expect(basic).toHaveValue('9000');
    await user.clear(basic);
    await user.type(basic, '10000');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Renewed for two more years.');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await screen.findByText(/^Recorded: the next contract of Majed Altajribi runs from/)).toBeInTheDocument();
    expect(screen.getByText("Documenting the renewal on the ministry's platform is still done there.")).toBeInTheDocument();
    const next = db.contracts.get(employeeId(8))![0]!;
    expect(next).toMatchObject({
      contract_type: 'FIXED',
      start_date: '2027-02-05',
      end_date: addDays('2027-02-05', 730),
      probation_end_date: null,
      basic_salary: 1000000,
      housing_allowance: 225000,
    });
  });

  describe('a pay that changes before the last day of the contract (T-0278, q970-8)', () => {
    /** Majed is paid 9,000 today, and 9,500 from 20 January on; his contract ends on 4 February. */
    async function renewal(permissions: typeof HR) {
      const { db } = mockApi();
      const contract = db.contracts.get(employeeId(8))![0]!;
      const pay = { basic_salary: 950_000, housing_allowance: contract.housing_allowance, other_allowances: contract.other_allowances };
      salariesOf(db).rows.set(contract.id, [{ no: 1, from: '2027-01-20', pay, entered: { basic_salary: 950_000 } }]);
      contract.pay_is_dated = true;
      const asked: string[] = [];
      const listen = http.get('*/v1/payroll/employees/:id/salary', ({ request }) => void asked.push(new URL(request.url).searchParams.get('on')!));
      const client = createMockApiClient([listen, ...createPeopleHandlers(db), ...createPayrollHandlers(createPayrollDb({ people: db }))]);
      const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions });
      await user.click(await screen.findByRole('button', { name: 'Decide on Majed Altajribi' }));
      const dialog = within(await screen.findByRole('dialog', { name: 'Decision on Majed Altajribi' }));
      await user.click(dialog.getByRole('radio', { name: /Renew the contract/ }));
      return {
        asked,
        dialog,
        renew: async () => {
          await user.type(dialog.getByLabelText(/^Reason/), 'Renewed for two more years.');
          await user.click(dialog.getByRole('button', { name: 'Record the decision' }));
          expect(await screen.findByText(/^Recorded: the next contract of Majed Altajribi runs from/)).toBeInTheDocument();
          return db.contracts.get(employeeId(8))![0]!;
        },
      };
    }

    it('fills the renewal with the pay of that last day', async () => {
      const { asked, dialog, renew } = await renewal(grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.eosExitManage, PERMISSION.payrollRunRead]));
      expect(asked).toEqual(['2027-02-04']);
      const basic = dialog.getByLabelText(/^Basic salary/);
      expect(basic).toHaveValue('9500');
      expect(basic).toHaveAccessibleDescription(/^Pay on the last day of this contract: .*9,500/);
      expect(await renew()).toMatchObject({ basic_salary: 950_000, housing_allowance: 225_000 });
    });

    it('a reader who may not read the pay of a day gets empty boxes and is told what empty means', async () => {
      const { asked, dialog, renew } = await renewal(HR);
      expect(asked).toEqual([]);
      const basic = dialog.getByLabelText(/^Basic salary/);
      expect(basic).toHaveValue('');
      expect(basic).toHaveAccessibleDescription(/Empty: that pay is kept\.$/);
      expect(await renew()).toMatchObject({ basic_salary: 950_000, housing_allowance: 225_000 });
    });
  });

  it('warns before not renewing a contract whose end passed', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Khalid Almithali' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Khalid Almithali' });
    await user.click(within(dialog).getByRole('radio', { name: /Do not renew/ }));
    expect(within(dialog).getByText(/The end date has passed\. If the person went on working, the contract may already be renewed or open-ended/)).toBeInTheDocument();
    expect(within(dialog).getByText(/Empty: .+\. Not before today\./)).toBeInTheDocument();
  });

  it('u771-1: not renewing before the end keeps the last working day on or before the end date', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Majed Altajribi' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Majed Altajribi' });
    await user.click(within(dialog).getByRole('radio', { name: /Do not renew/ }));
    const lastDay = within(dialog).getByLabelText(/^Last working day/);
    expect(lastDay).toHaveAttribute('max', '2027-02-04');
    expect(within(dialog).queryByText(/Ending a fixed-term contract before its end is not a non-renewal/)).not.toBeInTheDocument();
    fireEvent.change(lastDay, { target: { value: '2027-01-15' } });
    expect(within(dialog).getByText(/Ending a fixed-term contract before its end is not a non-renewal and may owe compensation \(Art\. 77\)/)).toBeInTheDocument();
    fireEvent.change(lastDay, { target: { value: '2027-02-10' } });
    expect(within(dialog).queryByText(/Ending a fixed-term contract before its end is not a non-renewal/)).not.toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'The project ends.');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByText(/^Not renewing ends the contract on its end date, .+\. A later last working day means work goes on after the end/)).toBeInTheDocument();
    expect(reviews.decisions).toHaveLength(0);
  });

  it('says in words that somebody decided first, and reads the list again', async () => {
    let lists = 0;
    const count = http.get('*/v1/people/contract-reviews', () => {
      lists += 1;
    });
    const decided = http.post('*/v1/people/contract-reviews/decision', () => refusal(409, 'CONFLICT', [{ field: 'decision', code: 'ALREADY_DECIDED' }]));
    const { client } = mockApi([count, decided]);
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Decide on Ahmad Alnamuthaji' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decision on Ahmad Alnamuthaji' });
    // Late probation: only a confirmation, already chosen.
    expect(within(dialog).getAllByRole('radio')).toHaveLength(1);
    expect(within(dialog).getByRole('radio', { name: /Confirm after probation/ })).toBeChecked();
    expect(within(dialog).getByText(/this records that it is over/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'x');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByText('Somebody decided this date a moment ago.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Show the list as it is now' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await waitFor(() => expect(lists).toBe(2));
  });

  it('keeps an opinion that decides nothing', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<ContractReviewsPage />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'Record an opinion on Khalid Almithali' }));
    const dialog = await screen.findByRole('dialog', { name: 'Opinion on Khalid Almithali' });
    expect(within(dialog).getAllByRole('radio').map((radio) => radio.closest('label')?.textContent)).toEqual(['Renew the contract', 'Do not renew']);
    await user.click(within(dialog).getByRole('radio', { name: 'Do not renew' }));
    await user.type(within(dialog).getByLabelText(/^Note/), 'The project ends.');
    await user.click(within(dialog).getByRole('button', { name: 'Save the opinion' }));
    expect(await screen.findByText(/^The opinion is saved\. It decides nothing/)).toBeInTheDocument();
    const khalid = card(/^Khalid Almithali/);
    expect(within(khalid).getByText('Do not renew')).toBeInTheDocument();
    expect(within(khalid).getByText('The project ends.')).toBeInTheDocument();
    expect(within(khalid).getByRole('button', { name: 'Change the opinion on Khalid Almithali' })).toHaveTextContent('Change the opinion');
    expect(reviews.decisions).toHaveLength(0);
  });
});

describe('end terms on the contract tab', () => {
  it('shows the named periods and the clause, and checks 180 days before saving', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={employeeId(3)} />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    expect(await screen.findByRole('heading', { level: 3, name: 'End terms of the contract' })).toBeInTheDocument();
    expect(screen.getByText('90 + 60 days, 150 in total')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Change the end terms' }));
    const dialog = await screen.findByRole('dialog', { name: 'End terms of the contract' });
    expect(within(dialog).getByText(/^First period: 90 days/)).toBeInTheDocument();
    expect(within(dialog).queryByText('The contract renews itself')).not.toBeInTheDocument(); // open-ended: no clause
    await user.type(within(dialog).getByLabelText(/^Period 3/), '40');
    expect(within(dialog).getByText('Together: 190 days of at most 180.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('All periods together are at most 180 days (Art. 53).')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/^Period 3/));
    await user.type(within(dialog).getByLabelText(/^Period 3/), '30');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The end terms are saved.')).toBeInTheDocument();
    expect(screen.getByText('90 + 60 + 30 days, 180 in total')).toBeInTheDocument();
    expect(reviews.terms.get('0f800000-0000-4000-8000-000000000004')).toEqual({ probation_periods: [90, 60, 30], renewal_clause_months: null });
  });

  it('says why the periods no longer change after a probation decision', async () => {
    const { client } = mockApi([
      http.put('*/v1/people/employees/:id/contracts/:contractId/end-terms', () => refusal(409, 'CONFLICT', [{ field: 'probation_periods', code: 'DECIDED' }])),
    ]);
    const { user } = renderScreen(<EmployeeProfilePage id={employeeId(3)} />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    await user.click(await screen.findByRole('button', { name: 'Change the end terms' }));
    const dialog = await screen.findByRole('dialog', { name: 'End terms of the contract' });
    await user.type(within(dialog).getByLabelText(/^Period 3/), '10');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('A probation decision is recorded on this contract, so its periods no longer change.')).toBeInTheDocument();
  });

  it('offers a renewal clause on a fixed-term contract, and only a fixed term for a non-Saudi', async () => {
    const { client, reviews } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={employeeId(8)} />, { client, locale: 'en', permissions: HR });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    const changes = await screen.findAllByRole('button', { name: 'Change the end terms' });
    await user.click(changes[0]!);
    const dialog = await screen.findByRole('dialog', { name: 'End terms of the contract' });
    await user.click(within(dialog).getByRole('checkbox', { name: 'The contract renews itself' }));
    await user.type(within(dialog).getByLabelText(/^Renewal length in months/), '24');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The end terms are saved.')).toBeInTheDocument();
    expect(reviews.terms.get('0f800000-0000-4000-8000-000000000009')).toEqual({ probation_periods: null, renewal_clause_months: 24 });

    await user.click(screen.getByRole('button', { name: 'Add contract' }));
    const add = await screen.findByRole('dialog', { name: 'Add contract' });
    const type = within(add).getByLabelText(/^Contract type/);
    expect(type).toHaveValue('FIXED');
    expect(within(type).getAllByRole('option').map((option) => option.textContent)).toEqual(['Fixed term']);
  });
});
