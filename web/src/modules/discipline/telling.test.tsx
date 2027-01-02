import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createDisciplineDb, createDisciplineHandlers, decideViolation, record, violationsOf } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeDisciplineTab, ViolationPage } from './ViolationsPages';

vi.setConfig({ testTimeout: 25_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord]);

/** One violation that HR has to tell the employee of. */
function setup({ nobody = false, extra = [] }: { nobody?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people, withViolations: false });
  Object.assign(db, { tellByTask: true, nobodyToTell: nobody });
  const employee = people.employees[1]!;
  const violation = record(db, { employee_id: employee.id, violation_code: 'late_up_to_15_min', occurred_on: addDays(db.today, -2) });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createDisciplineHandlers(db)]);
  return { db, people, employee, violation, client };
}

const open = (one: ReturnType<typeof setup>) => renderScreen(<ViolationPage id={one.violation.id} />, { client: one.client, permissions: HR, locale: 'en' });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('HR tells the employee of a violation (T-0327)', () => {
  it('says that he was not told, asks before it is recorded, and then starts his days', async () => {
    const one = setup();
    const { user } = open(one);
    expect(await screen.findByText(/The employee was not told of this violation yet/)).toBeInTheDocument();
    expect(screen.getByText(/the penalty cannot be approved/)).toBeInTheDocument();
    expect(screen.getByText(/Last date to tell the employee/)).toBeInTheDocument();
    expect(screen.queryByText(/before statement windows existed/)).toBeNull();
    expect(violationsOf(one.db, one.employee.id)).toEqual([]);

    await user.click(await screen.findByRole('button', { name: 'The employee was told' }));
    let dialog = await screen.findByRole('dialog', { name: /^Was .* told of the violation\?$/ });
    expect(within(dialog).getByText(/The company keeps the written proof itself/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Not yet' }));
    expect(one.violation.told_at).toBeNull();

    await user.click(screen.getByRole('button', { name: 'The employee was told' }));
    dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Yes, he was told' }));
    expect(await screen.findByText(/It was recorded that the employee was told\. He can give a statement until/)).toBeInTheDocument();
    expect(one.violation.told_at).not.toBeNull();
    await waitFor(() => expect(screen.queryByRole('button', { name: 'The employee was told' })).toBeNull());
    expect(violationsOf(one.db, one.employee.id)).toHaveLength(1);
  });

  it('makes it plain when nobody has the task', async () => {
    open(setup({ nobody: true }));
    expect(await screen.findByText(/no task to tell him is open/)).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'The employee was told' })).toBeInTheDocument();
  });

  it.each([
    ['discovered_on', 'DISCOVERED_OVER_30_DAYS_AGO', /Labour Law Art\. 69/],
    ['told_at', 'ALREADY_TOLD', /already recorded/],
    ['status', 'VIOLATION_NOT_PENDING', /decided or cancelled/],
  ])('shows the refusal of the server in the question: %s %s', async (field, code, words) => {
    const one = setup({
      extra: [http.post('*/v1/discipline/violations/:id/told', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field, code }] } }, { status: 409 }))],
    });
    const { user } = open(one);
    await user.click(await screen.findByRole('button', { name: 'The employee was told' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Yes, he was told' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(words);
    expect(within(dialog).queryByRole('button', { name: 'Yes, he was told' })).toBeNull();
  });

  it('cancelled before he was told: it does not say that he is notified, and there is no paper for him', async () => {
    const one = setup();
    const { user, unmount } = open(one);
    await user.click(await screen.findByRole('button', { name: 'Actions' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Cancel the case' }));
    expect(within(await screen.findByRole('dialog')).getByText(/so he is not notified/)).toBeInTheDocument();
    unmount();
    one.violation.status = 'CANCELLED';
    open(one);
    expect((await screen.findAllByText(/This case ended before the employee was told/)).length).toBeGreaterThan(0);
    expect(document.querySelector('article')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Actions' })).toBeNull();
  });
});

describe('the penalties in the file of an employee', () => {
  it('have the number, who reported them, and whether they still count', async () => {
    const one = setup();
    one.db.tellByTask = false;
    const old = record(one.db, { employee_id: one.employee.id, violation_code: 'absence_one_day', occurred_on: addDays(one.db.today, -210), investigation_notes: 'x' });
    decideViolation(one.db, old.id, true, addDays(one.db.today, -200));
    renderScreen(<EmployeeDisciplineTab employeeId={one.employee.id} />, { client: one.client, permissions: HR, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Employee violations' });
    const row = within(table).getByRole('rowheader', { name: 'Absence of one day without excuse' }).closest('tr')!;
    expect(await within(row).findByRole('cell', { name: '2' })).toBeInTheDocument();
    expect(within(row).getByRole('cell', { name: one.people.employees[3]!.full_name_en })).toBeInTheDocument();
    expect(within(row).getByText('Expired')).toBeInTheDocument();
    expect(await screen.findByText(/By category: Working hours \(2\)/)).toBeInTheDocument();
  });

  it('stay readable when the log cannot be read', async () => {
    const one = setup({ extra: [http.get('*/v1/discipline/log', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }))] });
    renderScreen(<EmployeeDisciplineTab employeeId={one.employee.id} />, { client: one.client, permissions: HR, locale: 'en' });
    expect(await screen.findByText(/who reported them could not be loaded/)).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Employee violations' })).toBeInTheDocument();
  });
});
