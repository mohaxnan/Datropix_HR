import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LeaveApprovalDetails } from './LeaveApprovalDetails';
import { paperRefusal, paperRequired, toTypeVersionInput, typeToVersionValues, validateTypeVersion } from './leaveModel';
import { LEAVE_PAPER_OWNER_TYPE } from './LeavePapers';
import { MyLeavePage } from './MyLeavePage';
import { RequestLeaveDialog } from './RequestLeaveDialog';

vi.setConfig({ testTimeout: 20_000 });

/** Sick leave of more than one day needs a paper. `opensPapers`: the signed-in user is HR. */
function mockApi({ opensPapers = false } = {}) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const files = createFilesDb({ checks: 0 });
  const db = createLeaveDb({ employees: people.employees, approvals, files, opensPapers });
  db.types.find((type) => type.code === 'SICK')!.paper_after_days = 1;
  const client = createMockApiClient([
    ...createFilesHandlers(files),
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(db),
  ]);
  const other = db.requests.find((request) => request.employee_id !== db.me && request.status === 'PENDING')!;
  const mine = db.requests.find((request) => request.employee_id === db.me)!;
  return { client, db, files, other, mine };
}

const en = (ui: ReactNode, client: ReturnType<typeof mockApi>['client'], codes: string[] = []) =>
  renderScreen(ui, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.leaveSubmit, PERMISSION.leaveRead, ...codes]) });
const photo = () => new File([new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])], 'photo.jpg', { type: 'image/jpeg' });

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('a paper with a leave request (T-0208)', () => {
  // u889-1: the days of the paper rule take their plural form, as the other limits do.
  it.each([
    ['en', 1, /a paper is needed for more than 1 day$/],
    ['en', 3, /a paper is needed for more than 3 days$/],
    ['ar', 1, /يلزم مستند إذا تجاوزت الإجازة هذه المدة: يوم واحد$/],
    ['ar', 2, /يلزم مستند إذا تجاوزت الإجازة هذه المدة: يومان$/],
    ['ar', 3, /يلزم مستند إذا تجاوزت الإجازة هذه المدة: 3 أيام$/],
    ['ar', 11, /يلزم مستند إذا تجاوزت الإجازة هذه المدة: 11 يومًا$/],
  ] as const)('the paper rule counts its days in words (%s, %i)', async (locale, days, sentence) => {
    const { client, db } = mockApi();
    const sick = { ...db.types.find((type) => type.code === 'SICK')!, paper_after_days: days };
    const { user } = renderScreen(<RequestLeaveDialog types={[sick]} balances={[]} onClose={() => {}} onSubmitted={() => {}} />, { client, locale });
    const dialog = await screen.findByRole('dialog');
    await user.selectOptions(dialog.querySelector('select')!, 'SICK');
    expect(within(dialog).getByText(sentence)).toBeInTheDocument();
    expect(dialog).not.toHaveTextContent(/\{\{|more than \d+ days? days|عن \d+$/);
  });

  // u889-2: an empty status region stays in the page for a screen reader, but out of the column, so the gap is there once.
  it('the status regions stay mounted while empty and take no place in the column; filled, they are in it again', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<RequestLeaveDialog types={db.types} balances={[]} onClose={() => {}} onSubmitted={() => {}} />, { client, locale: 'en' });
    const dialog = await screen.findByRole('dialog');
    const regions = [...dialog.querySelectorAll<HTMLElement>('[role="status"][aria-live="polite"]')];
    expect(regions).toHaveLength(2);
    for (const region of regions) {
      expect(region.matches(':empty')).toBe(true);
      // Out of the flex column only while empty (`:empty`), never hidden: `display: none` would end the live region.
      expect(region).toHaveClass('empty:absolute');
      expect(region.className).not.toMatch(/hidden|sr-only/);
    }
    await user.selectOptions(within(dialog).getByLabelText(/^Leave type/), 'SICK');
    await user.type(within(dialog).getByLabelText(/^From/), '2027-03-07');
    await user.type(within(dialog).getByLabelText(/^To/), '2027-03-07');
    await waitFor(() => expect(regions[1]!.matches(':empty')).toBe(false));
    expect(dialog.querySelectorAll('[role="status"][aria-live="polite"]')[1]).toBe(regions[1]);
  });

  it('is asked for before sending, and a photo goes with the request', async () => {
    const { client, db, files } = mockApi();
    const { user } = en(<MyLeavePage />, client);
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'SICK');
    // u889-1: the number goes through the plural of days.
    expect(dialog.getByText(/a paper is needed for more than 1 day$/)).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^From/), '2027-03-07');
    await user.type(dialog.getByLabelText(/^To/), '2027-03-07');
    // One day: the paper is offered, not required.
    expect(await dialog.findByText(/Optional\. You can also add it later\./)).toBeInTheDocument();
    await user.clear(dialog.getByLabelText(/^To/));
    await user.type(dialog.getByLabelText(/^To/), '2027-03-09');
    expect(await dialog.findByText(/This request is not taken without a paper\./, {}, { timeout: 4000 })).toBeInTheDocument();
    expect(dialog.getByText(/Your manager sees that a paper is attached, not its name or content\./)).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText('Attach the paper. This request is not taken without it.')).toBeInTheDocument();
    fireEvent.change(await dialog.findByTestId('attachments-photo'), { target: { files: [photo()] } });
    await dialog.findByText('Being checked');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Your leave request was sent for approval.')).toBeInTheDocument();
    const request = db.requests.at(-1)!;
    expect(files.files[0]!.record).toMatchObject({ owner_type: LEAVE_PAPER_OWNER_TYPE, owner_id: request.id });
    expect(screen.getByText('Paper attached, being checked')).toBeInTheDocument();
  });

  it('is one press away for a leave that needs none', async () => {
    const { client } = mockApi();
    const { user } = en(<MyLeavePage />, client);
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'ANNUAL');
    expect(dialog.queryByTestId('attachments-file')).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Attach a paper (optional)' }));
    expect(await dialog.findByTestId('attachments-file')).toBeInTheDocument();
  });
});

describe('who sees what', () => {
  it('the manager sees that a paper is there, and no way to it', async () => {
    const { client, files, other } = mockApi();
    seedFile(files, LEAVE_PAPER_OWNER_TYPE, other.id, { name: 'synthetic-medical.pdf' });
    en(<LeaveApprovalDetails leaveRequestId={other.id} />, client);
    expect(await screen.findByText('Paper attached')).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
    expect(document.body.textContent).not.toContain('synthetic-medical');
  });

  it('the employee adds later and opens, but does not remove', async () => {
    const { client, files, mine } = mockApi();
    const { user } = en(<MyLeavePage />, client);
    await user.click(await screen.findByRole('button', { name: /^Add a paper Annual leave from/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/ask HR to remove it/)).toBeInTheDocument();
    fireEvent.change(await dialog.findByTestId('attachments-file'), { target: { files: [photo()] } });
    expect(await dialog.findByRole('button', { name: 'Open photo.jpg' }, { timeout: 4000 })).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: /^Remove/ })).toBeNull();
    await user.click(dialog.getAllByRole('button', { name: 'Close' }).at(-1)!);
    expect(await screen.findByText('Paper attached')).toBeInTheDocument();
    expect(files.files[0]!.record.owner_id).toBe(mine.id);
  });

  it('HR does not remove a paper of his own leave', async () => {
    const { client, files, mine } = mockApi({ opensPapers: true });
    seedFile(files, LEAVE_PAPER_OWNER_TYPE, mine.id, { name: 'mine.pdf' });
    const { user } = en(<MyLeavePage />, client, [PERMISSION.leavePaperOpen]);
    await user.click(await screen.findByRole('button', { name: /^Show paper Annual leave from/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('button', { name: 'Open mine.pdf' })).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: /^Remove/ })).toBeNull();
    expect(dialog.getByText(/ask HR to remove it/)).toBeInTheDocument();
  });

  it('HR opens the paper and removes a wrong one; a closed request no longer changes', async () => {
    const { client, db, files, other } = mockApi({ opensPapers: true });
    const paper = seedFile(files, LEAVE_PAPER_OWNER_TYPE, other.id, { name: 'wrong.pdf' });
    const { user, unmount } = en(<LeaveApprovalDetails leaveRequestId={other.id} />, client, [PERMISSION.leavePaperOpen]);
    await user.click(await screen.findByRole('button', { name: /^Show paper/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(await dialog.findByRole('button', { name: 'Remove wrong.pdf' }));
    await user.click(dialog.getByRole('button', { name: 'Yes, remove it' }));
    await waitFor(() => expect(paper.status).toBe('REMOVED'));
    unmount();

    other.status = 'REJECTED';
    other.approval_request_id = null;
    paper.status = 'CLEAN';
    en(<LeaveApprovalDetails leaveRequestId={other.id} />, client, [PERMISSION.leavePaperOpen]);
    fireEvent.click(await screen.findByRole('button', { name: /^Show paper/ }));
    const closed = within(await screen.findByRole('dialog'));
    expect(await closed.findByRole('button', { name: 'Open wrong.pdf' })).toBeInTheDocument();
    expect(closed.getByText(/its papers no longer change/)).toBeInTheDocument();
    expect(closed.queryByRole('button', { name: /^Remove/ })).toBeNull();
    expect(closed.queryByTestId('attachments-file')).toBeNull();
    expect(db.opensPapers).toBe(true);
  });
});

describe('the rule of a leave type', () => {
  it('is always said, also when there is none', () => {
    const { db } = mockApi();
    const sick = db.types.find((type) => type.code === 'SICK')!;
    const values = typeToVersionValues(sick, '2026-12-17');
    expect(values).toMatchObject({ paper_rule: 'AFTER', paper_days: '1' });
    expect(toTypeVersionInput(values).paper_after_days).toBe(1);
    expect(toTypeVersionInput({ ...values, paper_rule: 'ALWAYS' }).paper_after_days).toBe(0);
    expect(toTypeVersionInput({ ...values, paper_rule: 'NEVER' })).toHaveProperty('paper_after_days', null);
    expect(validateTypeVersion({ ...values, paper_days: '0' }).paper_days).toBe('leave:types.paperRange');
    expect(validateTypeVersion({ ...values, paper_days: '' }).paper_days).toBe('leave:form.required');
  });

  it('counts MORE days than it says, and names a refused file', () => {
    expect([paperRequired(null, 30), paperRequired(0, null), paperRequired(2, 2), paperRequired(2, 3)]).toEqual([false, true, false, true]);
    expect(paperRefusal([{ field: 'paper_file_ids[1]', code: 'HARMFUL' }])).toBe('leave:paper.error.unusable');
    expect(paperRefusal([{ field: 'start_date', code: 'OVERLAPS' }])).toBeNull();
  });
});
