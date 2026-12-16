import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { linkLoanPapers } from '@/mocks/loansHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LOAN_PAPER_OWNER_TYPE } from './LoanPapers';
import { ALL, HR, mockApi } from './loans.testApi';

vi.setConfig({ testTimeout: 30_000 });

const photo = () => new File([new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])], 'signed.jpg', { type: 'image/jpeg' });

function open({ meIndex = 0, index = 0, permissions = ALL, seeded = false }: { meIndex?: number; index?: number; permissions?: Permissions; seeded?: boolean } = {}) {
  const files = createFilesDb({ checks: 0 });
  const api = mockApi(createFilesHandlers(files), { meIndex });
  linkLoanPapers(api.db, files);
  const loan = api.db.loans[index]!;
  if (seeded) seedFile(files, LOAN_PAPER_OWNER_TYPE, loan.id, { name: 'signed.pdf' });
  return { files, loan, ...renderScreen(<LoanPage id={loan.id} />, { client: api.client, permissions, locale: 'en' }) };
}

describe('the signed paper of a loan (T-0208)', () => {
  it('the employee adds a photo of it to his own loan and does not remove it, whatever else he may do', async () => {
    const { user, files, loan } = open();
    await user.click(await screen.findByRole('button', { name: /^Add a paper Signed papers/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/Only you and HR can open them\./)).toBeInTheDocument();
    fireEvent.change(await dialog.findByTestId('attachments-photo'), { target: { files: [photo()] } });
    expect(await dialog.findByRole('button', { name: 'Open signed.jpg' }, { timeout: 4000 })).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: /^Remove/ })).toBeNull();
    await user.click(dialog.getAllByRole('button', { name: 'Close' }).at(-1)!);
    expect(await screen.findByRole('button', { name: /^Papers: 1/ })).toBeInTheDocument();
    expect(files.files[0]!.record).toMatchObject({ owner_type: LOAN_PAPER_OWNER_TYPE, owner_id: loan.id });
  });

  it('who manages loans removes a wrong one', async () => {
    const { user, files } = open({ ...HR, seeded: true });
    await user.click(await screen.findByRole('button', { name: /^Papers: 1/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(await dialog.findByRole('button', { name: 'Remove signed.pdf' }));
    await user.click(dialog.getByRole('button', { name: 'Yes, remove it' }));
    await waitFor(() => expect(files.files[0]!.record.status).toBe('REMOVED'));
  });

  it('a manager sees how many there are and no way to them; without one, nothing', async () => {
    const manager = grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRead]);
    const first = open({ ...HR, permissions: manager, seeded: true });
    const part = within(await screen.findByRole('region', { name: 'Signed paper' }));
    expect(part.getByText(/Papers: 1/)).toBeInTheDocument();
    expect(part.queryByRole('button')).toBeNull();
    expect(document.body.textContent).not.toContain('signed.pdf');
    first.unmount();

    open({ ...HR, permissions: manager });
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Signed paper' })).toBeNull();
  });

  it('a closed loan keeps its papers and takes no new one', async () => {
    // The third loan is repaid.
    const { user, loan } = open({ ...HR, index: 2, seeded: true });
    expect(loan.status).toBe('COMPLETED');
    await user.click(await screen.findByRole('button', { name: /^Papers: 1/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('button', { name: 'Open signed.pdf' })).toBeInTheDocument();
    expect(dialog.queryByTestId('attachments-file')).toBeNull();
    expect(dialog.queryByRole('button', { name: /^Remove/ })).toBeNull();
  });
});
