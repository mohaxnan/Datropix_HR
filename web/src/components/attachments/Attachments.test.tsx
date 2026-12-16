import { attachmentsResources } from '@datropix/i18n/attachments';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type FilesDb, createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { Attachments, type AttachmentsProps } from '.';
import { PROBLEMS } from './fileRules';

const OWNER = '0a000000-0000-4000-8000-000000000001';
const OTHER = '0a000000-0000-4000-8000-000000000002';
const TYPE = 'synthetic_record';
/** The first question about the check comes after 2 seconds. */
const CHECKED = { timeout: 4000 };
const saved: Array<{ name: string; href: string }> = [];

beforeEach(() => {
  saved.length = 0;
  Object.assign(URL, {
    createObjectURL: vi.fn((blob: Blob) => `blob:${blob.type}`),
    revokeObjectURL: vi.fn(),
  });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    saved.push({ name: this.download, href: this.href });
  });
});
afterEach(() => {
  vi.restoreAllMocks();
});

const pdf = (name = 'receipt.pdf') => new File(['%PDF-1.7 synthetic'], name, { type: 'application/pdf' });

/** A form as a module will write it: a typed note, and the control beside it. */
function Form(props: Partial<AttachmentsProps>) {
  const [note, setNote] = useState('');
  const [ownerId, setOwnerId] = useState(props.ownerId === undefined ? OWNER : props.ownerId);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        setOwnerId(OWNER);
      }}
    >
      <label>
        Note <input value={note} onChange={(event) => setNote(event.target.value)} />
      </label>
      <Attachments ownerType={TYPE} {...props} ownerId={ownerId} />
      <button type="submit">Save</button>
    </form>
  );
}

function open(db: FilesDb, props: Partial<AttachmentsProps> = {}, locale: 'ar' | 'en' = 'en') {
  return renderScreen(<Form {...props} />, { client: createMockApiClient(createFilesHandlers(db)), locale });
}

const choose = async (files: File[]) => {
  fireEvent.change(await screen.findByTestId('attachments-file'), { target: { files } });
};
const row = (name: string) => screen.getByText(name, { selector: 'p bdi' }).closest('li') as HTMLElement;

describe('attachments control', () => {
  it('attach → being checked → ready → open through the personal link', async () => {
    const db = createFilesDb({ checks: 0 });
    const onSummaryChange = vi.fn();
    const { user } = open(db, { onSummaryChange });
    expect(await screen.findByText('No files attached.')).toBeVisible();
    await choose([pdf()]);
    expect(await screen.findByText('Being checked')).toBeVisible();
    expect(within(row('receipt.pdf')).queryByRole('button', { name: /^Open/ })).toBeNull();

    const openButton = await screen.findByRole('button', { name: 'Open receipt.pdf' }, CHECKED);
    // The link lives for 60 seconds, so it is asked for at the click and not before.
    expect(db.links.size).toBe(0);
    await user.click(openButton);
    await waitFor(() => expect(saved).toEqual([{ name: 'receipt.pdf', href: 'blob:application/pdf' }]));
    expect(db.links.size).toBe(1);
    expect(await screen.findByText('The file was downloaded. Find it in your downloads.')).toBeVisible();
    expect(onSummaryChange).toHaveBeenLastCalledWith({ loaded: true, pending: 0, notUploaded: 0, attached: 1, checkFailed: 0 });
    const log = screen.getByRole('log');
    for (const said of [/Started uploading/, /uploaded and being checked/, /ready to open/, /was downloaded/]) {
      expect(within(log).getByText(said)).toBeInTheDocument();
    }
  });

  it('the summary says when the number of files is known', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER);
    const onSummaryChange = vi.fn();
    open(db, { onSummaryChange });
    expect(await screen.findByRole('button', { name: 'Open sample.pdf' })).toBeVisible();
    expect(onSummaryChange.mock.calls[0]?.[0]).toMatchObject({ loaded: false, attached: 0 });
    expect(onSummaryChange).toHaveBeenLastCalledWith({ loaded: true, pending: 0, notUploaded: 0, attached: 1, checkFailed: 0 });
  });

  it('the summary tells the files that failed the check apart', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER);
    seedFile(db, TYPE, OWNER, { name: 'harmful.pdf', status: 'INFECTED' });
    seedFile(db, TYPE, OWNER, { name: 'unclear.pdf', status: 'SCAN_FAILED' });
    const onSummaryChange = vi.fn();
    open(db, { onSummaryChange });
    await waitFor(() =>
      expect(onSummaryChange).toHaveBeenLastCalledWith({ loaded: true, pending: 0, notUploaded: 0, attached: 3, checkFailed: 2 }),
    );
  });

  it('a record that is not saved yet: the file waits, the form saves, then the file goes', async () => {
    const db = createFilesDb();
    const { user } = open(db, { ownerId: null });
    await choose([pdf()]);
    expect(await screen.findByText('Uploads after saving')).toBeVisible();
    expect(db.files).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Being checked')).toBeVisible();
    expect(db.files[0]?.record).toMatchObject({ owner_id: OWNER, status: 'QUARANTINED' });
  });

  it('storage off: one sentence, the form still works, and what was typed stays', async () => {
    const db = createFilesDb({ storageOff: true });
    const { user } = open(db, { ownerId: null });
    await user.type(screen.getByLabelText('Note'), 'lunch');
    await choose([pdf()]);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/Attaching files is not available right now/)).toBeVisible();
    expect(within(row('receipt.pdf')).getByText('Not uploaded')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Choose files' })).toBeNull();
    expect(screen.getByLabelText('Note')).toHaveValue('lunch');

    db.storageOff = false;
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Being checked')).toBeVisible();
  });

  it('each refused file gets its own sentence and is not sent', async () => {
    const db = createFilesDb();
    const { user } = open(db);
    await screen.findByText('No files attached.');
    await choose([new File(['PK'], 'sheet.xlsx'), new File([], 'empty.pdf')]);
    expect(await screen.findByText('This type is not accepted. Attach the file as PDF, JPEG or PNG.')).toBeVisible();
    expect(await within(row('empty.pdf')).findByText('The file is empty. Choose another one.')).toBeVisible();
    expect(db.files).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'Dismiss sheet.xlsx' }));
    expect(screen.queryByText('sheet.xlsx', { selector: 'p bdi' })).toBeNull();
  });

  it('removal asks first; the focus never falls to the top of the page', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER, { name: 'old.pdf' });
    const { user } = open(db);
    await user.click(await screen.findByRole('button', { name: 'Remove old.pdf' }));
    expect(screen.getByRole('button', { name: 'Keep the file' })).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(row('old.pdf')).toHaveFocus();
    expect(db.files[0]?.record.status).toBe('CLEAN');

    await user.click(screen.getByRole('button', { name: 'Remove old.pdf' }));
    await user.click(screen.getByRole('button', { name: 'Yes, remove it' }));
    expect(await screen.findByText('No files attached.')).toBeVisible();
    expect(db.files[0]?.record.status).toBe('REMOVED');
    expect(screen.getByRole('group', { name: 'Attachments' })).toHaveFocus();
  });

  it('harmful and unchecked files never open, and say what to do', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER, { name: 'bad.pdf', status: 'INFECTED' });
    seedFile(db, TYPE, OWNER, { name: 'odd.pdf', status: 'SCAN_FAILED' });
    open(db);
    expect(await screen.findByText(/It will not be opened\. Remove it and attach a clean copy\./)).toBeVisible();
    expect(screen.getByText(/cannot be opened\. Press “Check again”/)).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Open/ })).toBeNull();
    const offered = (name: string) => within(row(name)).getAllByRole('button').map((button) => button.textContent);
    expect(offered('bad.pdf')).toEqual(['Remove bad.pdf']);
    expect(offered('odd.pdf')).toEqual(['Check again odd.pdf', 'Remove odd.pdf']);
  });

  it('checked again when the scanner answers: opens only after it passed, and the focus stays on the file', async () => {
    const db = createFilesDb({ checks: 0, scannerDown: false });
    seedFile(db, TYPE, OWNER, { name: 'unclear.pdf', status: 'SCAN_FAILED' });
    const { user } = open(db);
    await user.click(await screen.findByRole('button', { name: 'Check again unclear.pdf' }));
    expect(await within(row('unclear.pdf')).findByText('Being checked')).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Open/ })).toBeNull();
    expect(row('unclear.pdf')).toHaveFocus();
    expect(await screen.findByRole('button', { name: 'Open unclear.pdf' }, { timeout: 4000 })).toBeVisible();
  });

  it('the run was sent meanwhile: it says so, and nothing was started', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER, { name: 'unclear.pdf', status: 'SCAN_FAILED' });
    const { user } = open(db);
    db.closed.add(OWNER);
    await user.click(await screen.findByRole('button', { name: 'Check again unclear.pdf' }));
    expect(await screen.findByText(/^The payroll run was sent for approval or locked/, { selector: 'p.font-medium' })).toBeVisible();
    expect(db.files[0]?.record.status).toBe('SCAN_FAILED');
  });

  it('a closed record: files open, and nothing else is offered', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER, { name: 'old.pdf' });
    seedFile(db, TYPE, OWNER, { name: 'bad.pdf', status: 'INFECTED' });
    seedFile(db, TYPE, OWNER, { name: 'odd.pdf', status: 'SCAN_FAILED' });
    open(db, { readOnly: true });
    await screen.findByText('Harmful file');
    const buttons = within(screen.getByRole('group', { name: 'Attachments' })).getAllByRole('button');
    expect(buttons.map((button) => button.textContent)).toEqual(['Open old.pdf']);
    expect(screen.queryByText(/Remove it/)).toBeNull();
    expect(screen.queryByTestId('attachments-file')).toBeNull();
  });

  it('no right to see the files: says so and offers nothing', async () => {
    open(createFilesDb({ hidden: new Set([OTHER]) }), { ownerId: OTHER });
    expect(await screen.findByText('You do not have permission to see the attachments of this record.')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Choose files' })).toBeNull();
  });

  it('ten files: adding stops, with the reason', async () => {
    const db = createFilesDb();
    for (let i = 0; i < 10; i += 1) seedFile(db, TYPE, OWNER, { name: `${i}.pdf` });
    open(db);
    expect(await screen.findByText(/You have reached the limit of files \(10\)/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Choose files' })).toBeDisabled();
  });

  it('no button of the control submits the form around it', async () => {
    const db = createFilesDb();
    seedFile(db, TYPE, OWNER, { name: 'old.pdf' });
    open(db);
    await screen.findByText('Ready');
    for (const button of within(screen.getByRole('group', { name: 'Attachments' })).getAllByRole('button')) {
      expect(button).toHaveAttribute('type', 'button');
    }
  });

  it('Arabic, right to left: states and refusals are in Arabic', async () => {
    open(createFilesDb(), {}, 'ar');
    expect(await screen.findByText('لا توجد ملفات مرفقة.')).toBeVisible();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    await choose([new File(['hello'], 'رسالة.pdf'), pdf('إيصال.pdf')]);
    expect(await screen.findByText('الملف تالف، أو ليس PDF أو JPEG أو PNG فعلاً. اختر نسخة أخرى.')).toBeVisible();
    expect(await screen.findByText('قيد الفحص')).toBeVisible();
  });

  it('every problem has a sentence (the i18n test compares the two languages)', () => {
    expect(Object.keys(attachmentsResources.ar.problem).sort()).toEqual([...PROBLEMS].sort());
  });

  it('the control itself cannot be loaded: the form stays, and retry brings it', async () => {
    const load = vi.fn(() => import('./AttachmentControl'));
    load.mockRejectedValueOnce(new TypeError('chunk'));
    const { user } = renderScreen(
      <>
        <input aria-label="Note" defaultValue="lunch" />
        <Attachments ownerType={TYPE} ownerId={OWNER} load={load} />
      </>,
      { client: createMockApiClient(createFilesHandlers(createFilesDb())), locale: 'en' },
    );
    const alert = await screen.findByRole('alert');
    expect(screen.getByLabelText('Note')).toHaveValue('lunch');
    await user.click(within(alert).getByRole('button'));
    expect(await screen.findByText('No files attached.')).toBeVisible();
  });
});
