import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';

/** T-0254 S4: holidays as ranges with a scope, confirmed by HR, and what an edit does to leave requests. */

function mockApi() {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, withRequests: false });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db, people };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/admin/leave?tab=holidays');
});

describe('Holidays as ranges', () => {
  it('shows a proposed range with its Hijri and Gregorian dates and confirms it with its whole range', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await user.selectOptions(await screen.findByLabelText('السنة'), '2027');
    const table = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    const row = within(table).getByRole('row', { name: /عيد الفطر/ });
    expect(within(row).getByText('مقترحة، لم تُعتمد')).toBeInTheDocument();
    // A range of four days, the Hijri date beside the Gregorian one.
    expect(within(row).getByText('من 1 شوال 1448 · 09 مارس 2027 إلى 4 شوال 1448 · 12 مارس 2027 (4 أيام)')).toBeInTheDocument();
    expect(within(row).getByText('الشركة كلها')).toBeInTheDocument();
    expect(screen.getByText(/^عطلة واحدة مقترحة لم تُعتمد بعد/)).toBeInTheDocument();

    await user.click(within(row).getByRole('button', { name: /^اعتماد التواريخ: عيد الفطر/ }));
    const dialog = await screen.findByRole('dialog', { name: 'اعتماد تواريخ العطلة' });
    await user.click(within(dialog).getByRole('button', { name: 'اعتماد التواريخ' }));
    expect(await screen.findByText(/^اعتُمدت تواريخ العطلة عيد الفطر/)).toBeInTheDocument();
    // q736-7: the PUT is a full replacement, so the confirmation carries the whole range and scope.
    expect(db.holidayPuts?.at(-1)).toMatchObject({ holiday_date: '2027-03-09', end_date: '2027-03-12', applies_to: 'COMPANY', status: 'CONFIRMED' });
    expect(db.holidays.find((h) => h.code === 'EID_AL_FITR' && h.holiday_date === '2027-03-09')).toMatchObject({ end_date: '2027-03-12', status: 'CONFIRMED' });
    expect(await screen.findByText('لم يمسّ التغيير أي طلب إجازة.')).toBeInTheDocument();
  });

  it('keeps the range and the chosen places when only the name is edited (q736-7)', async () => {
    const { client, db, people } = mockApi();
    const unit = people.employees[0]!.org_unit_id!;
    db.holidays.push({
      id: '60000000-0000-4000-8000-0000000000aa',
      holiday_date: '2027-06-06',
      end_date: '2027-06-08',
      code: 'BRANCH_DAY',
      name_ar: 'يوم الفرع',
      name_en: 'Branch day',
      description: null,
      status: 'CONFIRMED',
      applies_to: 'CHOSEN',
      work_location_ids: [],
      area_ids: [],
      org_unit_ids: [unit],
      extends_probation: false,
    });
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await user.selectOptions(await screen.findByLabelText('السنة'), '2027');
    const table = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    await user.click(within(table).getByRole('button', { name: /^تعديل: يوم الفرع/ }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل العطلة' });
    expect(within(dialog).getByRole('radio', { name: 'مواقع أو مناطق أو إدارات أختارها' })).toBeChecked();
    const name = within(dialog).getByLabelText(/^الاسم بالإنجليزية/);
    await user.clear(name);
    await user.type(name, 'Branch holiday');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ تعديل العطلة يوم الفرع.')).toBeInTheDocument();
    expect(db.holidayPuts?.at(-1)).toEqual({
      holiday_date: '2027-06-06',
      end_date: '2027-06-08',
      code: 'BRANCH_DAY',
      name_ar: 'يوم الفرع',
      name_en: 'Branch holiday',
      applies_to: 'CHOSEN',
      work_location_ids: [],
      area_ids: [],
      org_unit_ids: [unit],
      extends_probation: false,
    });
  });

  it('lists the pending requests counted again and the approved ones the edit touches', async () => {
    const { client, db, people } = mockApi();
    // National Day 2027-09-23 is a Thursday: Sunday–Thursday counts 4 working days with it.
    seed(db, people.employees[1]!.id, 'ANNUAL', '2027-09-19', '2027-09-23', 'PENDING');
    seed(db, people.employees[2]!.id, 'ANNUAL', '2027-09-19', '2027-09-23', 'APPROVED');
    expect(db.requests.map((r) => r.days)).toEqual([4, 4]);
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await user.selectOptions(await screen.findByLabelText('السنة'), '2027');
    const table = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    await user.click(within(table).getByRole('button', { name: /^تعديل: اليوم الوطني/ }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل العطلة' });
    const from = within(dialog).getByLabelText(/^من/);
    await user.clear(from);
    await user.type(from, '2027-09-24');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));

    const result = await screen.findByRole('region', { name: 'أثر التغيير على طلبات الإجازة' });
    expect(within(result).getByText(/^أُعيد عدّ طلب معلّق واحد/)).toBeInTheDocument();
    const recounted = within(result).getByRole('table', { name: 'طلبات معلّقة أُعيد عدّها' });
    expect(within(recounted).getByText('4 أيام')).toBeInTheDocument();
    expect(within(recounted).getByText('5 أيام')).toBeInTheDocument();
    expect(within(result).getByRole('table', { name: 'طلبات معتمدة يمسّها التغيير' })).toBeInTheDocument();
    expect(db.requests.map((r) => [r.status, r.days])).toEqual([
      ['PENDING', 5],
      ['APPROVED', 4],
    ]);
  });

  it('adds a holiday for chosen departments and shows the refusals of the form and the server', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    await user.selectOptions(await screen.findByLabelText('Year'), '2027');
    await user.click(await screen.findByRole('button', { name: 'Add holiday' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a public holiday' });
    await user.type(within(dialog).getByLabelText(/^From/), '2027-11-01');
    await user.type(within(dialog).getByLabelText(/^To/), '2027-10-30');
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'يوم الشركة');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Company day');
    await user.type(within(dialog).getByLabelText(/^Code/), 'company_day');
    await user.click(within(dialog).getByRole('radio', { name: 'Work locations, areas or departments I choose' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('The last day is before the first day.')).toBeInTheDocument();
    expect(within(dialog).getByText(/^Choose at least one work location, area or department/)).toBeInTheDocument();

    const to = within(dialog).getByLabelText(/^To/);
    await user.clear(to);
    await user.type(to, '2027-11-02');
    const departments = within(dialog).getByRole('group', { name: 'Departments' });
    await user.click(await within(departments).findByRole('checkbox', { name: 'Finance' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The holiday Company day was added.')).toBeInTheDocument();
    expect(db.holidays.at(-1)).toMatchObject({ code: 'COMPANY_DAY', end_date: '2027-11-02', applies_to: 'CHOSEN', status: 'CONFIRMED' });
    const table = await screen.findByRole('table', { name: 'Public holidays 2027' });
    expect(within(within(table).getByRole('row', { name: /Company day/ })).getByText('Finance')).toBeInTheDocument();
  });

  it('shows the list without any action to a reader who may not manage holidays', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, permissions: grantedPermissions([PERMISSION.leaveRead]) });
    await user.selectOptions(await screen.findByLabelText('السنة'), '2027');
    const table = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    expect(within(table).getByText('اليوم الوطني')).toBeInTheDocument();
    expect(within(table).queryByRole('button')).toBeNull();
    expect(screen.queryByRole('button', { name: 'إضافة عطلة' })).toBeNull();
    expect(screen.getByText(/^عطلة واحدة مقترحة لم تعتمدها الموارد البشرية بعد/)).toBeInTheDocument();
  });
});
