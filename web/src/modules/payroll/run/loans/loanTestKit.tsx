import { todayCivilDate } from '@datropix/date-utils';
import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { type LoansDb, createLoansDb, createLoansHandlers, linkLoanPapers, linkSettlementFiles, seedRunLoans } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { linkRunLoans } from '@/mocks/runLoans';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { losingAnswers } from '@/test/lostAnswers';
import { PayrollRunPage } from '../../PayrollRunPage';

// The run page with loans in it, and how a person works on them (T-0279 S2, T-0278 S4): for the tests of both.

export const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
export const EVERY = [...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.loansRead, PERMISSION.loansManage];
export const HR = grantedPermissions(EVERY);
export const NOW = monthOf(todayCivilDate());
export const at = (n: number) => shiftMonth(NOW, n);
export const label = (month: string) => new Intl.DateTimeFormat('ar-SA-u-ca-gregory-nu-latn', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

/** Person 3 repays 500.00 a month since six months, and an advance; person 1 is signed in and has a loan of his own. */
export async function setup({ count = 8, extra, prepare, lost = () => false }: { count?: number; /** Carried out, and the answer never arrives. */ lost?: (request: Request) => boolean; extra?: (dbs: { loans: LoansDb; payroll: PayrollDb }) => RequestHandler[]; prepare?: (dbs: { loans: LoansDb; payroll: PayrollDb }) => void } = {}) {
  const people = createPeopleDb({ count });
  const files = createFilesDb();
  const payroll = createPayrollDb({ people });
  const loans = createLoansDb({ people });
  linkLoanPapers(loans, files);
  linkSettlementFiles(loans, files);
  const { long, advance } = seedRunLoans(loans);
  linkRunLoans(payroll, loans);
  seedFile(files, 'loan_paper', long.id, { name: 'agreement.pdf' });
  const run = payroll.runs.find((one) => one.month === NOW)!;
  calculate(payroll, run);
  const dbs = { loans, payroll };
  prepare?.(dbs);
  const client = createMockApiClient(losingAnswers([
    ...(extra?.(dbs) ?? []),
    http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: loans.meEmployeeId })),
    ...createPeopleHandlers(people),
    ...createFilesHandlers(files),
    ...createLoansHandlers(loans),
    ...createPayrollHandlers(payroll),
  ], lost));
  const person = people.employees[2]!;
  const show = (permissions = HR, locale: 'ar' | 'en' = 'ar') =>
    renderScreen(
      <ThemeScopeProvider value="payroll">
        <PayrollRunPage runId={run.id} />
      </ThemeScopeProvider>,
      { client, permissions, locale },
    );
  const row = async (id = person.id) => {
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    return within(document.querySelector<HTMLElement>(`tr[data-employee="${id}"]`)!);
  };
  return { ...dbs, files, client, run, long, advance, person, people, show, row };
}
export type Api = Awaited<ReturnType<typeof setup>>;
export type User = ReturnType<Api['show']>['user'];

export const drawer = async (name: string) => within(await screen.findByRole('dialog', { name }));
/** From the column of the table to the drawer of his loans. */
export async function openLoans(api: Api, user: User, id?: string) {
  await user.click((await api.row(id)).getByRole('button', { name: /^.*\(سلفة،/ }));
  const panel = await drawer('خصومات القروض');
  await panel.findAllByRole('region');
  return panel;
}
export const card = (api: Api, id = api.long.id) => within(document.querySelector<HTMLElement>(`[data-loan="${id}"]`)!);
export async function openSchedule(api: Api, user: User) {
  await openLoans(api, user);
  await user.click(await card(api).findByRole('button', { name: 'تعديل السلفة' }));
  return drawer('تعديل السلفة');
}
/** A row of the schedule as it is read. */
export const rowOf = (month: string) => document.querySelector<HTMLTableRowElement>(`tr[data-month="${month}"]`)!;
export const read = (month: string) => [...rowOf(month).cells].slice(0, 4).map((cell) => cell.textContent!.trim());
export const choose = async (user: User, month: string, action: string) => {
  // The actions come once it is known who reads.
  await user.click(await within(rowOf(month)).findByRole('button', { name: `إجراءات قسط ${label(month)}` }));
  await user.click(await screen.findByRole('menuitem', { name: action }));
};
export async function setAmount(user: User, month: string, text: string) {
  await choose(user, month, 'تغيير مبلغ الخصم');
  const dialog = await drawer('تغيير مبلغ الخصم');
  await user.clear(dialog.getByRole('textbox'));
  await user.type(dialog.getByRole('textbox'), text);
  return dialog;
}
export const openRows = (api: Api) => api.long.installments.filter((item) => item.status === 'SCHEDULED').map((item) => [item.due_month, item.amount]);
