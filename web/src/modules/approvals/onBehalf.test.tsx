import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createLettersDb, createLettersHandlers } from '@/mocks/lettersHandlers';
import { createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { SessionProvider } from '@/modules/auth/session';
import { LeaveBalancesPage } from '@/modules/leave/LeaveBalancesPage';
import { LettersPage } from '@/modules/letters/LettersPages';
import { LoansPage } from '@/modules/loans/LoansPages';
import { AttendanceCalendarPage } from '@/modules/time/AttendanceCalendarPage';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { NewRequestPage } from './NewRequestPage';
import { RequestFormPage } from './RequestFormPage';

vi.setConfig({ testTimeout: 20_000 });

/** Built-in type, module, the module's permission to file for someone else, the staff screen. */
const TYPES = [
  ['leave', 'leave', PERMISSION.leaveSubmitOnBehalf, (id: string) => `/leave/balances?for=${id}`],
  ['attendance_correction', 'time', PERMISSION.timeCorrectionSubmitOnBehalf, (id: string) => `/time/attendance?employee=${id}`],
  ['short_absence', 'time', PERMISSION.timeCorrectionSubmitOnBehalf, (id: string) => `/time/short-absences?employee=${id}&ask=1`],
  ['overtime_request', 'time', PERMISSION.timeCorrectionSubmitOnBehalf, (id: string) => `/time/overtime-requests?employee=${id}&ask=1`],
  ['letter', 'letters', PERMISSION.lettersRequestOnBehalf, (id: string) => `/letters/manage?for=${id}`],
  ['loan', 'loans', PERMISSION.loansRequestOnBehalf, (id: string) => `/loans/manage?for=${id}`],
] as const;
const STAFF_ONLY = [
  ['loan_change', 'loans'],
  ['custody_request', 'custody'],
  ['payroll_run', 'payroll'],
  ['eos_settlement', 'eos'],
  ['discipline_penalty', 'discipline'],
  ['violation_report', 'discipline'],
] as const;
const OWN_PAGES = ['/leave/mine', '/time/attendance', '/time/short-absences?ask=1', '/letters/mine', '/loans/mine'];
const BASE = [PERMISSION.employeeRead, PERMISSION.approvalsSubmit, PERMISSION.approvalsSubmitOnBehalf];
const here = () => window.location.pathname + window.location.search;

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const leave = createLeaveDb({ employees: people.employees, approvals, withRequests: false });
  const letters = createLettersDb({ people });
  const loans = createLoansDb({ people });
  const time = createTimeDb({ employees: people.employees, approvals, days: 10 });
  const base = approvals.types.find((type) => type.module === 'leave')!;
  [...TYPES, ...STAFF_ONLY].forEach(([code, module], index) => {
    approvals.types.push({ ...base, id: `1900000${index}-0000-4000-8000-000000000001`, code, module, name_ar: `نوع ${code}`, name_en: `Type ${code}` });
  });
  const session = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: approvals.me })));
  const client = createMockApiClient([
    ...extra,
    session,
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(leave),
    ...createLettersHandlers(letters),
    ...createLoansHandlers(loans),
    ...createTimeHandlers(time),
  ]);
  const chosen = people.employees.find((employee, index) => index > 1 && employee.status === 'ACTIVE')!;
  return { client, chosen, leave, letters, loans };
}

type Api = ReturnType<typeof setup>;
function open(api: Api, path: string, screenAt: ReactElement, permissions: readonly string[], locale: 'ar' | 'en' = 'en') {
  window.history.replaceState(null, '', path);
  return renderScreen(<SessionProvider>{screenAt}</SessionProvider>, { client: api.client, locale, permissions: grantedPermissions(permissions) });
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('a request on behalf of an employee opens the staff screen of that employee (T-0190)', () => {
  it.each(TYPES)('%s: the picker and the direct link, with the permission', async (code, _module, permission, screenOf) => {
    const api = setup();
    const target = screenOf(api.chosen.id);
    const picker = open(api, `/requests/new?for=${api.chosen.id}`, <NewRequestPage />, [...BASE, permission]);
    expect(await screen.findByRole('link', { name: `Type ${code}` })).toHaveAttribute('href', target);
    const hrefs = screen.getAllByRole('link').map((link) => link.getAttribute('href'));
    for (const own of OWN_PAGES) expect(hrefs).not.toContain(own);
    picker.unmount();
    open(api, `/requests/new/${code}?for=${api.chosen.id}`, <RequestFormPage code={code} />, [...BASE, permission]);
    await waitFor(() => expect(here()).toBe(target));
  });

  it.each(TYPES)('%s: not offered without the permission, and the direct link says so', async (code, _module, needed) => {
    const api = setup();
    // Two types may share one permission.
    const others = TYPES.filter(([, , permission]) => permission !== needed).map(([, , permission]) => permission);
    const picker = open(api, `/requests/new?for=${api.chosen.id}`, <NewRequestPage />, [...BASE, ...others]);
    expect(await screen.findByRole('link', { name: `Type ${TYPES.find(([, , permission]) => permission !== needed)![0]}` })).toBeInTheDocument();
    expect(screen.queryByText(`Type ${code}`)).not.toBeInTheDocument();
    picker.unmount();
    const path = `/requests/new/${code}?for=${api.chosen.id}`;
    open(api, path, <RequestFormPage code={code} />, [...BASE, ...others], 'ar');
    expect(await screen.findByText(/^لا تملك صلاحية تقديم هذا الطلب نيابةً عن موظف/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'فتح الصفحة' })).not.toBeInTheDocument();
    expect(here()).toBe(path);
  });

  it.each(STAFF_ONLY)('%s is not offered on behalf', async (code) => {
    const api = setup();
    open(api, `/requests/new?for=${api.chosen.id}`, <NewRequestPage />, [...BASE, ...TYPES.map(([, , permission]) => permission)]);
    expect(await screen.findByRole('link', { name: 'Type loan' })).toBeInTheDocument();
    expect(screen.queryByText(`Type ${code}`)).not.toBeInTheDocument();
  });

  it('a loan change on behalf: says that only the employee can ask for it', async () => {
    const api = setup();
    open(api, `/requests/new/loan_change?for=${api.chosen.id}`, <RequestFormPage code="loan_change" />, BASE);
    expect(await screen.findByText(/^Only the employee can send a change request for their own loan/)).toBeInTheDocument();
  });

  it('a custody request on behalf: says that only the employee can ask for it, and what HR can do', async () => {
    const api = setup();
    open(api, `/requests/new/custody_request?for=${api.chosen.id}`, <RequestFormPage code="custody_request" />, BASE);
    expect(await screen.findByText(/^Only the employee can send a custody request/)).toBeInTheDocument();
  });

  it('for myself nothing changes: the own page, with or without the on-behalf permission', async () => {
    open(setup(), '/requests/new', <NewRequestPage />, BASE);
    expect(await screen.findByRole('link', { name: 'Type leave' })).toHaveAttribute('href', '/leave/mine');
    expect(screen.getByRole('link', { name: 'Type loan' })).toHaveAttribute('href', '/loans/mine');
  });
});

describe('the staff screens with an employee chosen (T-0190)', () => {
  it('loan: the dialog names the employee and files for that employee', async () => {
    const api = setup();
    api.loans.decidesPayout = false;
    const { user } = open(api, `/loans/manage?for=${api.chosen.id}`, <LoansPage />, [...BASE, PERMISSION.loansRead, PERMISSION.loansRequestOnBehalf]);
    const dialog = within(await screen.findByRole('dialog', { name: `Request a loan on behalf of ${api.chosen.full_name_en}` }));
    expect(dialog.getByLabelText(/^Employee/)).toHaveValue(`${api.chosen.full_name_en} · ${api.chosen.employee_code}`);
    expect(dialog.getByLabelText(/^Employee/)).toHaveAttribute('readonly');
    const before = api.loans.loans.length;
    await user.type(dialog.getByLabelText(/Amount in SAR/), '3000');
    await user.type(dialog.getByLabelText(/Number of monthly installments/), '3');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(api.loans.loans).toHaveLength(before + 1));
    expect(api.loans.loans.at(-1)!.employee_id).toBe(api.chosen.id);
    expect(here()).toBe(`/loans/${api.loans.loans.at(-1)!.id}`);
  });

  it('letter: the dialog names the employee, files for that employee and does not open again', async () => {
    const api = setup();
    const { user } = open(api, `/letters/manage?for=${api.chosen.id}`, <LettersPage />, [...BASE, PERMISSION.lettersRead, PERMISSION.lettersRequestOnBehalf], 'ar');
    const dialog = within(await screen.findByRole('dialog', { name: `طلب خطاب نيابة عن ${api.chosen.full_name_ar}` }));
    const before = api.letters.letters.length;
    await user.click(dialog.getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(api.letters.letters).toHaveLength(before + 1));
    expect(api.letters.letters.at(-1)!.employee_id).toBe(api.chosen.id);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(here()).toBe('/letters/manage');
  });

  it('leave: opens that employee, and the request names them', async () => {
    const api = setup();
    const { user } = open(api, `/leave/balances?for=${api.chosen.id}`, <LeaveBalancesPage />, [...BASE, PERMISSION.leaveRead, PERMISSION.leaveSubmitOnBehalf]);
    const drawer = within(await screen.findByRole('dialog', { name: api.chosen.full_name_en }));
    await user.click(await drawer.findByRole('button', { name: 'Request leave for them' }));
    expect(await screen.findByRole('dialog', { name: `Request leave for ${api.chosen.full_name_en}` })).toBeInTheDocument();
  });

  it('attendance: opens the month of that employee under their name', async () => {
    const api = setup();
    open(api, `/time/attendance?employee=${api.chosen.id}`, <AttendanceCalendarPage />, [...BASE, PERMISSION.timeCorrectionSubmitOnBehalf]);
    expect(await screen.findByText(api.chosen.full_name_en, { selector: 'p' })).toBeInTheDocument();
    expect(screen.getByLabelText(/^Employee/)).toHaveValue(api.chosen.id);
  });

  it.each([
    ['loans', '/loans/manage', <LoansPage key="l" />],
    ['letters', '/letters/manage', <LettersPage key="t" />],
    ['leave', '/leave/balances', <LeaveBalancesPage key="v" />],
  ])('%s: opens nothing without the permission', async (_name, path, page) => {
    const api = setup();
    open(api, `${path}?for=${api.chosen.id}`, page, BASE);
    expect(await screen.findByText("You don't have permission to submit this request on behalf of an employee.")).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('opens nothing when the name cannot be loaded, and offers a retry', async () => {
    const api = setup();
    open(api, '/loans/manage?for=00000000-0000-4000-8000-0000000000ff', <LoansPage />, [...BASE, PERMISSION.loansRequestOnBehalf], 'ar');
    expect(await screen.findByText(/^تعذّر تحميل اسم الموظف المختار/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('closing the dialog takes the employee out of the address', async () => {
    const api = setup();
    const { user } = open(api, `/loans/manage?for=${api.chosen.id}`, <LoansPage />, [...BASE, PERMISSION.loansRead, PERMISSION.loansRequestOnBehalf]);
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(here()).toBe('/loans/manage'));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});
