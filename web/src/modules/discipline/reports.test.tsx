import { screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, http, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_MANAGER, assignMock, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { linkReportRequests } from '@/mocks/disciplineDemo';
import { closeReportMock, createDisciplineDb, createDisciplineHandlers, linkDisciplineFiles, reportMock } from '@/mocks/disciplineHandlers';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { renderScreen } from '@/test/fakeApi';
import { ReportPage, ReportsPage } from './ReportPages';
import { earliestReport, reportRefusal, sentOn, validateReport, validateReportUpdate } from './reportModel';

vi.setConfig({ testTimeout: 25_000 });

const MANAGER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineReport]);
const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord]);

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people, withViolations: false });
  const files = createFilesDb();
  linkDisciplineFiles(db, files);
  const approvals = createApprovalsDb({ withRequests: false });
  linkReportRequests(db, approvals);
  const posted: unknown[] = [];
  const watch = http.post('*/v1/discipline/reports', async ({ request }) => {
    posted.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([watch, ...extra, ...createPeopleHandlers(people), ...createFilesHandlers(files), ...createApprovalsHandlers(approvals), ...createDisciplineHandlers(db)]);
  const report = (description = 'Smoked in the meeting room.') =>
    reportMock(db, { employee_id: people.employees[1]!.id, violation_code: 'smoking_in_banned_area', occurred_on: db.today, description, severity: 'HIGH' });
  return { client, db, people, files, approvals, posted, report };
}

beforeEach(() => window.history.replaceState(null, '', '/discipline/reports'));

describe('the report form', () => {
  const today = '2026-12-20';
  const values = { employee_id: 'e', violation_code: 'late', occurred_on: today, occurred_time: '', severity: '' as const, description: ' seen ' };

  it('takes a violation of the last 30 days only and leaves the severity to the rule', () => {
    expect(validateReport(values, today, true).body).toEqual({ employee_id: 'e', violation_code: 'late', occurred_on: today, occurred_time: null, description: 'seen' });
    expect(earliestReport(today)).toBe('2026-11-20');
    expect(validateReport({ ...values, occurred_on: '2026-11-20' }, today, true).body).not.toBeNull();
    expect(validateReport({ ...values, occurred_on: '2026-11-19' }, today, true).errors.occurred_on).toBe('report.error.tooOld');
    expect(validateReport({ ...values, occurred_on: '2026-12-21' }, today, true).errors.occurred_on).toBe('record.error.future');
    expect(validateReport({ ...values, description: ' ' }, today, true).errors.description).toBe('form.required');
    expect(validateReport({ ...values, description: ' ' }, today, false).body).toMatchObject({ description: null });
  });

  it('a correction counts the 30 days from the day the report was sent, in Riyadh (q1184-3)', () => {
    // 22:00 UTC is already the next day in Riyadh.
    const reportedOn = sentOn({ created_at: '2026-12-31T22:00:00Z' });
    expect(reportedOn).toBe('2027-01-01');
    const on = (occurred_on: string) => validateReportUpdate({ occurred_on, occurred_time: '', description: 'x' }, reportedOn, true).errors.occurred_on;
    expect(on('2026-12-05')).toBeUndefined();
    expect(on('2026-12-02')).toBeUndefined();
    expect(on('2026-12-01')).toBe('report.error.tooOldWhenSent');
    expect(on('2027-01-02')).toBe('report.error.afterSent');
  });

  it('puts the refusals of the server on the fields', () => {
    const failure = (field: string, code: string) => ({ details: [{ field, code }] }) as unknown as Parameters<typeof reportRefusal>[0];
    expect(reportRefusal(failure('occurred_on', 'TOO_FAR_BACK'))).toEqual({ occurred_on: 'report.error.tooOld' });
    expect(reportRefusal(failure('employee_id', 'OWN_VIOLATION_RECORD'))).toEqual({ employee_id: 'report.error.own' });
    expect(reportRefusal(failure('violation_code', 'INACTIVE'))).toEqual({ violation_code: 'record.error.typeInactive' });
  });

  it('sends the report, and says that nothing is recorded and nobody told yet', async () => {
    const { client, db, people, posted } = mockApi();
    window.history.replaceState(null, '', '/discipline/reports?new=1');
    const { user } = renderScreen(<ReportsPage />, { client, permissions: MANAGER, locale: 'en' });
    const dialog = await screen.findByRole('dialog', { name: 'Report a violation' });
    await user.click(within(dialog).getByRole('button', { name: 'Send the report' }));
    // Whether words are needed is known with the rule.
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(2);
    const employee = dialog.querySelector<HTMLSelectElement>('select[name="employee_id"]')!;
    await waitFor(() => expect(employee.options.length).toBeGreaterThan(3));
    await user.selectOptions(employee, people.employees[1]!.id);
    const rule = dialog.querySelector<HTMLSelectElement>('select[name="violation_code"]')!;
    await waitFor(() => expect(rule.querySelector('option[value="smoking_in_banned_area"]')).not.toBeNull());
    await user.selectOptions(rule, 'smoking_in_banned_area');
    await user.click(within(dialog).getByRole('button', { name: 'Send the report' }));
    expect(within(dialog).getByText('This field is required.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^What happened/), 'Smoked in the meeting room.');
    await user.click(within(dialog).getByRole('button', { name: 'Send the report' }));
    await waitFor(() => expect(db.reports).toHaveLength(1));
    expect(posted).toEqual([{ employee_id: people.employees[1]!.id, violation_code: 'smoking_in_banned_area', occurred_on: db.today, occurred_time: null, description: 'Smoked in the meeting room.' }]);
    expect(db.violations).toHaveLength(0);
    expect(window.location.pathname).toBe(`/discipline/reports/${db.reports[0]!.id}`);
  });
});

describe('the reports', () => {
  it('offers reporting only to who may report, and filters by state', async () => {
    const { client, db, report } = mockApi();
    report();
    closeReportMock(db, report('Second one.'), 'REJECTED');
    const { unmount } = renderScreen(<ReportsPage />, { client, permissions: HR, locale: 'en' });
    expect(within(await screen.findByRole('table', { name: 'Violation reports' })).getAllByRole('row')).toHaveLength(3);
    expect(screen.queryByRole('button', { name: 'Report a violation' })).toBeNull();
    unmount();
    const { user } = renderScreen(<ReportsPage />, { client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Report a violation' })).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'Rejected' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'Violation reports' })).getAllByRole('row')).toHaveLength(2));
  });

  it('an approved one says it became a violation and that the penalty has an approval of its own', async () => {
    const { client, db, report } = mockApi();
    const one = report();
    closeReportMock(db, one, 'APPROVED');
    renderScreen(<ReportPage id={one.id} />, { client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByText(/That approves no penalty: the penalty has an approval of its own/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open violation number 1' })).toHaveAttribute('href', `/discipline/violations/${db.violations[0]!.id}`);
    expect(db.violations[0]!.status).toBe('PENDING_APPROVAL');
  });

  it('a returned one is corrected and sent again; a waiting one cannot be changed', async () => {
    const { client, db, approvals, files, report } = mockApi();
    const one = report();
    seedFile(files, 'discipline_violation', one.id, { name: 'meeting-room.pdf' });
    const { unmount } = renderScreen(<ReportPage id={one.id} />, { client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByText(/the employee was told nothing/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Correct and send again' })).toBeNull();
    unmount();

    const request = approvals.requests.find((candidate) => candidate.id === one.approval_request_id)!;
    Object.assign(request, { status: 'RETURNED' });
    const { user } = renderScreen(<ReportPage id={one.id} />, { client, permissions: MANAGER, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Correct and send again' }));
    const dialog = await screen.findByRole('dialog', { name: 'Correct the report and send it again' });
    const words = within(dialog).getByLabelText(/^What happened/);
    await user.clear(words);
    await user.type(words, 'Smoked in the corridor.');
    await user.click(within(dialog).getByRole('button', { name: 'Save and send again' }));
    expect(await screen.findByText('The report was sent for approval again.')).toBeInTheDocument();
    expect(db.reports[0]!.description).toBe('Smoked in the corridor.');
    expect(request.status).toBe('IN_APPROVAL');
  });

  it('a corrected one whose rule is not offered any more: not said to be optional, and the refusal stands at the field (q1204-3)', async () => {
    const one = mockApi([
      http.put('*/v1/discipline/reports/:id', () =>
        HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'description', code: 'REQUIRED' }] } }, { status: 400 }),
      ),
    ]);
    const reported = one.report();
    one.db.types.find(({ code }) => code === 'smoking_in_banned_area')!.active = false;
    Object.assign(one.approvals.requests.find(({ id }) => id === reported.approval_request_id)!, { status: 'RETURNED' });
    const { user } = renderScreen(<ReportPage id={reported.id} />, { client: one.client, permissions: MANAGER, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Correct and send again' }));
    const dialog = await screen.findByRole('dialog', { name: 'Correct the report and send it again' });
    await user.clear(within(dialog).getByLabelText(/^What happened/));
    expect(within(dialog).queryByText(/^Optional for this violation/)).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Save and send again' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
  });

  it('says so when the report does not exist for the reader', async () => {
    const { client } = mockApi();
    renderScreen(<ReportPage id="d4000000-0000-4000-8000-0000000000ff" />, { client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByText('Report not found')).toBeInTheDocument();
  });
});

describe('the request of a report', () => {
  it('shows who decides what was reported and what approving does not do; approving records the violation', async () => {
    const { client, db, approvals, report } = mockApi();
    const one = report();
    const request = approvals.requests.find((candidate) => candidate.id === one.approval_request_id)!;
    Object.assign(request, { requester_membership_id: MOCK_MANAGER });
    assignMock(request, approvals.me);
    Object.assign(request, { assignee_role_code: null, steps: request.steps.slice(0, 1) });
    const { user } = renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: MANAGER, locale: 'en' });
    const card = await screen.findByRole('region', { name: 'Details of the report' });
    expect(await within(card).findByText('Smoked in the meeting room.')).toBeInTheDocument();
    expect(within(card).getByText('High')).toBeInTheDocument();
    expect(within(card).getByText(/the penalty is then approved or rejected on its own/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Approve' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: /approv/i }));
    await waitFor(() => expect(db.violations).toHaveLength(1));
    expect(await screen.findByText(/recorded as violation number 1/)).toBeInTheDocument();
  });
});
