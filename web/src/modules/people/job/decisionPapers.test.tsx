import { fireEvent, screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactElement } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers, linkDecisionPapers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { until } from '@/test/until';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { JobChangesPage } from './JobChangesPage';

vi.setConfig({ testTimeout: 40_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);
/** Employee 1 has a planned move, employee 2 one that could not be done; employee 0 is signed in. */
const MOVING = employeeId(1);

function open(page: ReactElement, permissions: Permissions = HR, extra: RequestHandler[] = []) {
  const db = createPeopleDb({ count: 8 });
  const files = createFilesDb({ checks: 0 });
  linkDecisionPapers(db, files);
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: employeeId(0) }));
  const client = createMockApiClient([...extra, me, ...createFilesHandlers(files), ...createPeopleHandlers(db)]);
  return { db, files, ...renderScreen(page, { client, permissions, locale: 'en' }) };
}
const at = (id: string, tab: string) => {
  window.history.replaceState(null, '', `/people/employees/${id}?tab=${tab}`);
  return <EmployeeProfilePage id={id} />;
};
const photo = () => new File([new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])], 'decision.jpg', { type: 'image/jpeg' });

describe('the paper of a decision (T-0208)', () => {
  it('a move: HR adds a photo of it, and the card counts it', async () => {
    const { user, db, files } = open(at(MOVING, 'job'));
    await user.click(await screen.findByRole('button', { name: /^Add the paper of the decision Paper of the decision: From/ }, { timeout: 10_000 }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/The employee does not see it from his account\./)).toBeInTheDocument();
    fireEvent.change(await dialog.findByTestId('attachments-photo'), { target: { files: [photo()] } });
    await dialog.findByText('Being checked');
    await user.click(dialog.getAllByRole('button', { name: 'Close' }).at(-1)!);
    expect(await screen.findByRole('button', { name: /^Papers: 1/ })).toBeInTheDocument();
    const change = db.job.changes.find((one) => one.employee.id === MOVING)!;
    expect(files.files[0]!.record).toMatchObject({ owner_type: 'employment_change_paper', owner_id: change.id });
  });

  it('a raise: offered right after the contract is saved, and found again in the history', async () => {
    const { user, db, files } = open(at(MOVING, 'contract'));
    await user.click(await screen.findByRole('button', { name: /^Edit contract/ }));
    const form = within(await screen.findByRole('dialog'));
    const basic = form.getByLabelText(/^Basic/);
    await user.clear(basic);
    await user.type(basic, '9000');
    await user.click(form.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/Do you have the paper of this decision\?/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^Add the paper of the decision/ }));
    const dialog = within(await screen.findByRole('dialog'));
    fireEvent.change(await dialog.findByTestId('attachments-file'), { target: { files: [photo()] } });
    await dialog.findByText('Being checked');
    await user.click(dialog.getAllByRole('button', { name: 'Close' }).at(-1)!);
    expect(screen.queryByText(/Do you have the paper of this decision\?/)).toBeNull();

    const line = db.events.get(MOVING)![0]!;
    expect(files.files[0]!.record).toMatchObject({ owner_type: 'employment_event_paper', owner_id: line.id });
    await user.click(screen.getByRole('tab', { name: 'History' }));
    const history = within(await screen.findByRole('list', { name: 'Employment history' }));
    expect(history.getByRole('button', { name: /^Papers: 1/ })).toBeInTheDocument();
    // Hiring is no decision of this kind: no paper, and nobody is told of it.
    expect(history.getAllByRole('button')).toHaveLength(2);
    expect(history.getAllByRole('button', { name: /^Tell people/ })).toHaveLength(1);
  });

  it('who only reads the file opens the paper; a move that was not made takes no change', async () => {
    const { user, db, files } = open(<JobChangesPage />, READER);
    const [planned, failed] = [db.job.changes[0]!, db.job.changes[1]!];
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Add the paper of the decision/ })).toBeNull();
    seedFile(files, 'employment_change_paper', failed.id, { name: 'decision.pdf' });
    await user.selectOptions(screen.getByRole('combobox'), 'FAILED');
    await user.click(await screen.findByRole('button', { name: /^Papers: 1/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('button', { name: 'Open decision.pdf' })).toBeInTheDocument();
    expect(dialog.getByText(/This change was not made/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: /^Remove/ })).toBeNull();
    expect(dialog.queryByTestId('attachments-file')).toBeNull();
    expect(document.body.textContent).not.toContain(planned.id);
  });

  it('in his own file nobody adds one', async () => {
    const own = employeeId(0);
    const { db } = open(at(own, 'history'));
    db.events.set(own, [
      { id: '0f400000-0000-4000-8000-0000000000ff', employee_id: own, event_type: 'SALARY_CHANGE', effective_date: '2026-01-01', changes: [], created_at: '2026-01-01T09:00:00Z' },
    ]);
    const history = within(await screen.findByRole('list', { name: 'Employment history' }));
    expect(history.getByText('Salary change')).toBeInTheDocument();
    await until(() => expect(history.queryByRole('button')).toBeNull());
  });
});

describe('telling people of a salary change (T-0280)', () => {
  const RAISE = '0f400000-0000-4000-8000-0000000000fe';
  const NOTIFY = '*/v1/people/employees/:id/events/:event/notify';
  async function history(extra: RequestHandler[] = [], permissions: Permissions = HR) {
    const view = open(at(MOVING, 'history'), permissions, extra);
    view.db.events.set(MOVING, [
      {
        id: RAISE, employee_id: MOVING, event_type: 'SALARY_CHANGE', effective_date: '2026-03-01', changes: [], created_at: '2026-03-01T09:00:00Z',
        salary_change_kind: 'RAISE', past_not_paid: { agreed_from: '2026-01-01', reason: 'Agreed to pay from March' },
      },
    ]);
    return { ...view, list: within(await screen.findByRole('list', { name: 'Employment history' })) };
  }
  async function dialogOf({ user, list }: Awaited<ReturnType<typeof history>>) {
    await user.click(await list.findByRole('button', { name: /^Tell people/ }));
    return within(await screen.findByRole('dialog'));
  }
  const refusal = (field: string, code: string, error = 'CONFLICT') => HttpResponse.json({ error: { code: error, message: 'x', request_id: 'r', details: [{ field, code }] } }, { status: 409 });

  it('the history says the kind, and that closed months are not paid, with the reason', async () => {
    const { list } = await history();
    expect(list.getByText('Kind: a raise or another change of the salary')).toBeInTheDocument();
    expect(list.getByText('Agreed to pay from March').parentElement!.textContent).toMatch(/^The raise was agreed from .*2026 and is paid from .*2026\. The locked months between are not paid\./);
  });

  it('asks for somebody, tells each once, and says who may open the paper', async () => {
    const view = await history();
    const dialog = await dialogOf(view);
    expect(dialog.getByText(/^Everybody you choose learns that the pay of this employee changed/)).toBeInTheDocument();
    await view.user.click(dialog.getByRole('button', { name: 'Tell them' }));
    expect(await dialog.findByText('Choose at least one person.')).toBeInTheDocument();
    const people = dialog.getByRole('combobox', { name: /^Whom to tell/ });
    await until(() => expect(people.querySelectorAll('option').length).toBeGreaterThan(3));
    await view.user.selectOptions(people, employeeId(3));
    await view.user.selectOptions(people, MOVING);
    view.db.told = new Set([`${RAISE}:${MOVING}`]);
    await view.user.click(dialog.getByRole('button', { name: 'Tell them' }));
    const result = within(await dialog.findByRole('status', { name: 'What came of it' }));
    const [first, himself] = result.getAllByRole('listitem').map((one) => one.textContent);
    expect(first).toContain('Got the notice.');
    expect(first).toContain('May open the employment history and the paper of the decision.');
    expect(himself).toContain('Was told of this change before');
    expect(himself).toContain('It is this employee’s own pay.');
    expect(dialog.queryByRole('button', { name: 'Tell them' })).toBeNull();
  });

  it.each([
    ['no answer', () => HttpResponse.error(), /^The server did not answer, so the notice may have been sent/, true],
    ['his own pay', () => refusal('employee_id', 'OWN_RECORD'), 'You cannot tell people of your own pay.', false],
    ['somebody is gone', () => refusal('employee_ids', 'NOT_FOUND'), /^One of the people you chose can no longer be found/, true],
    ['the change is gone', () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'r', details: [] } }, { status: 404 }), /^This change can no longer be found/, false],
  ])('%s: said, and sent again only where that helps', async (_, answer, said, again) => {
    const view = await history([http.post(NOTIFY, answer)]);
    const dialog = await dialogOf(view);
    const people = dialog.getByRole('combobox', { name: /^Whom to tell/ });
    await until(() => expect(people.querySelectorAll('option').length).toBeGreaterThan(3));
    await view.user.selectOptions(people, employeeId(3));
    await view.user.click(dialog.getByRole('button', { name: 'Tell them' }));
    expect(await dialog.findByText(said)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Tell them' }) !== null).toBe(again);
  });

  it('who only reads the file tells nobody', async () => {
    const { list } = await history([], READER);
    expect(await list.findByText('Salary change')).toBeInTheDocument();
    expect(list.queryByRole('button', { name: /^Tell people/ })).toBeNull();
  });
});
