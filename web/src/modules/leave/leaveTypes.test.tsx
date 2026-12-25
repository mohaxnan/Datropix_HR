import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';

vi.setConfig({ testTimeout: 30_000 });

function mockApi() {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, withCompanyType: true });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('Leave types settings (T-0248 S3)', () => {
  it('lists the law types and the company types apart, with no delete anywhere', async () => {
    const { client } = mockApi();
    renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    expect(within(law).getByRole('row', { name: /Bereavement leave/ })).toHaveTextContent('Art. 113');
    expect(within(law).getByRole('row', { name: /Bereavement leave/ })).toHaveTextContent('event date required');
    const company = screen.getByRole('table', { name: 'Company types' });
    const training = within(company).getByRole('row', { name: /Training leave/ });
    expect(training).toHaveTextContent('Employees by rules');
    expect(training).toHaveTextContent('at most 15 days a year');
    expect(training).toHaveTextContent('On');
    expect(screen.queryByRole('button', { name: /delete/i })).not.toBeInTheDocument();
  });

  it('refuses below the law as it is typed, with the law value, and saves within it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    await user.click(within(law).getByRole('button', { name: 'New version: Bereavement leave' }));
    const dialog = await screen.findByRole('dialog', { name: 'New version of Bereavement leave' });
    expect(within(dialog).getByText('Source: the labour law, Art. 113')).toBeInTheDocument();

    await user.selectOptions(within(dialog).getByLabelText(/^Event date/), 'NONE');
    expect(within(dialog).getByText('This type is counted from the event, so the event date stays required.')).toBeInTheDocument();
    const max = within(dialog).getByLabelText(/^Maximum per request/);
    await user.clear(max);
    await user.type(max, '3');
    expect(within(dialog).getByText('The law gives up to 5 days: make the limit 5 or more, or leave it empty.')).toBeInTheDocument();
    const before = db.types.length;
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(db.types).toHaveLength(before);
    expect(within(dialog).getByLabelText(/^Maximum per request/)).toHaveAttribute('aria-invalid', 'true');

    await user.selectOptions(within(dialog).getByLabelText(/^Event date/), 'REQUIRED');
    await user.clear(max);
    await user.type(max, '7');
    expect(within(dialog).queryByText(/^The law|^This type is counted/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^A new version of Bereavement leave was saved/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'BEREAVEMENT', max_days: 7, event_rule: 'REQUIRED' });
  });

  it('adds a company type with its code made from the name, and tells how approval chains see a private one', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Company types' });
    await user.click(screen.getByRole('button', { name: 'Add a company type' }));
    const dialog = await screen.findByRole('dialog', { name: 'Company leave type' });
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'إجازة تطوع');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Volunteer leave');
    expect(within(dialog).getByLabelText(/^Code/)).toHaveValue('co_volunteer_leave');
    await user.selectOptions(within(dialog).getByLabelText(/^Pay/), 'UNPAID');
    await user.type(within(dialog).getByLabelText(/^Maximum per calendar year/), '5');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Private type (a health or family reason)' }));
    expect(within(dialog).getByText(/set the chain's condition to “leave type = private”/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Add type' }));

    expect(await screen.findByText(/^Volunteer leave was added, in force from/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({
      code: 'co_volunteer_leave',
      origin: 'COMPANY',
      balance_rule: 'NONE',
      pay_bp: 0,
      max_days_per_year: 5,
      private: true,
      self_service: true,
      audience: null,
    });
    const company = await screen.findByRole('table', { name: 'Company types' });
    expect(within(company).getByRole('row', { name: /Volunteer leave/ })).toHaveTextContent('Every active employee');
  });

  it('says when the code is taken', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Company types' });
    await user.click(screen.getByRole('button', { name: 'Add a company type' }));
    const dialog = await screen.findByRole('dialog', { name: 'Company leave type' });
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'تدريب');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Training');
    const code = within(dialog).getByLabelText(/^Code/);
    await user.clear(code);
    await user.type(code, 'co_training');
    const before = db.types.length;
    await user.click(within(dialog).getByRole('button', { name: 'Add type' }));
    expect(await within(dialog).findByText('The company has a type with this code (even a stopped one); choose another.')).toBeInTheDocument();
    expect(db.types).toHaveLength(before);
  });

  it('chooses who may ask, in Arabic', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await screen.findByRole('table', { name: 'أنواع خاصة بالمنشأة' });
    await user.click(screen.getByRole('button', { name: 'إضافة نوع خاص بالمنشأة' }));
    const dialog = await screen.findByRole('dialog', { name: 'نوع إجازة خاص بالمنشأة' });
    await user.type(within(dialog).getByLabelText(/^الاسم بالعربية/), 'إجازة دراسية');
    await user.type(within(dialog).getByLabelText(/^الاسم بالإنجليزية/), 'Study leave');
    await user.click(within(dialog).getByRole('radio', { name: 'موظفون حسب شروط' }));
    const months = within(dialog).getByLabelText(/^أقل مدة خدمة بالأشهر/);
    await user.type(months, '700');
    await user.click(within(dialog).getByRole('button', { name: 'إضافة النوع' }));
    expect(within(dialog).getByText('اكتب عددًا من 1 إلى 600.')).toBeInTheDocument();
    await user.clear(months);
    await user.type(months, '12');
    await user.click(within(dialog).getByRole('button', { name: 'إضافة النوع' }));
    expect(await screen.findByText(/^أُضيف النوع إجازة دراسية/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'co_study_leave', audience: { min_service_months: 12 } });
  });
});
