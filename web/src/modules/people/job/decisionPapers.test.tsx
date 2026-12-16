import { fireEvent, screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import type { ReactElement } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers, linkDecisionPapers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { JobChangesPage } from './JobChangesPage';

vi.setConfig({ testTimeout: 40_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);
/** Employee 1 has a planned move, employee 2 one that could not be done; employee 0 is signed in. */
const MOVING = employeeId(1);

function open(page: ReactElement, permissions: Permissions = HR) {
  const db = createPeopleDb({ count: 8 });
  const files = createFilesDb({ checks: 0 });
  linkDecisionPapers(db, files);
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: employeeId(0) }));
  const client = createMockApiClient([me, ...createFilesHandlers(files), ...createPeopleHandlers(db)]);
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
    // Hiring is no decision of this kind.
    expect(history.getAllByRole('button')).toHaveLength(1);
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
    await vi.waitFor(() => expect(history.queryByRole('button')).toBeNull());
  });
});
