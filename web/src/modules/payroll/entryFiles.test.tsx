import { todayCivilDate } from '@datropix/date-utils';
import { useState } from 'react';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type FilesDb, createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { ENTRY_OWNER_TYPE, EntryFilesField } from './EntryFiles';
import { PayrollRunPage } from './PayrollRunPage';
import { PayTab } from './PayTab';
import type { RunStatus } from './payrollTypes';

// A file beside an addition or a deduction (T-0111 F3). Invented files only.
vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const MANAGE = [...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts];
const pdf = (name = 'fine.pdf') => new File(['%PDF-1.7 synthetic'], name, { type: 'application/pdf' });

beforeEach(() => window.history.replaceState(null, '', '/'));

async function setup({ files = createFilesDb(), extra = [] as RequestHandler[], withEntry = false } = {}) {
  const people = createPeopleDb({ count: 4 });
  const db = createPayrollDb({ people, files });
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const client = createMockApiClient([...extra, ...createFilesHandlers(files), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const person = people.employees[0]!;
  if (withEntry) {
    await client.POST('/v1/payroll/runs/{run_id}/entries', {
      params: { path: { run_id: run.id } },
      body: { employee_id: person.id, kind: 'DEDUCTION', code: 'TRAFFIC_FINE', amount: 5_000 },
    });
  }
  return { client, db, files, run, person };
}
type Setup = Awaited<ReturnType<typeof setup>>;

async function openEntries(api: Setup, permissions: readonly (typeof MANAGE)[number][] = MANAGE, locale: 'ar' | 'en' = 'en') {
  const view = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: grantedPermissions([...permissions]), locale });
  await view.user.click(await screen.findByRole('button', { name: locale === 'en' ? 'Additions, deductions and overtime' : 'الإضافات والحسميات والعمل الإضافي' }));
  return view;
}

/** The employee's file with the "add deduction" dialog filled in and one file chosen. */
async function fillDeduction(api: Setup, names = ['fine.pdf']) {
  const { person } = api;
  const employee = { id: person.id, legal_entity_id: person.legal_entity_id, name: person.full_name_en ?? '', code: person.employee_code };
  const view = renderScreen(<PayTab employee={employee} />, { client: api.client, permissions: grantedPermissions(MANAGE), locale: 'en' });
  await view.user.click(await screen.findByRole('button', { name: 'Add deduction' }));
  const dialog = await screen.findByRole('dialog');
  await within(dialog).findByText(/ · Draft$/);
  await view.user.type(within(dialog).getByRole('combobox', { name: /^Type/ }), 'Broken tool');
  await view.user.type(within(dialog).getByLabelText(/Amount in SAR/), '50');
  fireEvent.change(await within(dialog).findByTestId('attachments-file'), { target: { files: names.map((name) => pdf(name)) } });
  // Files are read one after the other.
  await waitFor(() => expect(within(dialog).getAllByText('Uploads after saving')).toHaveLength(names.length));
  return { ...view, dialog, save: within(dialog).getByRole('button', { name: /^Save/ }) };
}

/** Holds every upload until `release` is called. */
function heldUpload() {
  let release = () => {};
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  // No answer from this handler: the request goes on to the files mock.
  return { gate, release: () => release(), handler: http.put('*/v1/files/:id/content', async () => void (await gate)) };
}

describe('a file on a new addition or deduction', () => {
  it('the file field works in any other form: it waits for the id of the stored entry, then uploads', async () => {
    const api = await setup({ withEntry: true });
    const entryId = api.db.entries[0]!.id;
    const onSummaryChange = vi.fn();
    function OtherForm() {
      const [id, setId] = useState<string | null>(null);
      return (
        <>
          <EntryFilesField entryId={id} onSummaryChange={onSummaryChange} />
          <button type="button" onClick={() => setId(entryId)}>
            Store
          </button>
        </>
      );
    }
    const { user } = renderScreen(<OtherForm />, { client: api.client, permissions: grantedPermissions(MANAGE), locale: 'en' });
    expect(await screen.findByText(/Everyone in the company who may view payroll runs/)).toBeInTheDocument();
    fireEvent.change(await screen.findByTestId('attachments-file'), { target: { files: [pdf()] } });
    expect(await screen.findByText('Uploads after saving')).toBeInTheDocument();
    expect(api.files.files).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'Store' }));
    await waitFor(() => expect(onSummaryChange).toHaveBeenLastCalledWith({ loaded: true, pending: 0, notUploaded: 0, attached: 1, checkFailed: 0 }));
    expect(api.files.files[0]?.record).toMatchObject({ owner_type: ENTRY_OWNER_TYPE, owner_id: entryId });
  });

  it('saves the entry, uploads, and closes by itself when the file has arrived', async () => {
    const upload = heldUpload();
    const api = await setup({ extra: [upload.handler] });
    const { user, dialog, save } = await fillDeduction(api);
    expect(api.files.files).toHaveLength(0);
    await user.click(save);

    // Stored; the dialog waits for the file, and nothing closes it.
    expect(await within(dialog).findByText(/The item is saved. Its files are uploading now/)).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(1);
    expect(within(dialog).queryByLabelText(/Amount in SAR/)).toBeNull();
    expect(within(dialog).getByRole('button', { name: 'Uploading…' })).toBeDisabled();
    await user.keyboard('{Escape}');
    expect(dialog).toBeInTheDocument();

    upload.release();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.db.entries).toHaveLength(1);
    expect(api.files.files[0]?.record).toMatchObject({ owner_type: ENTRY_OWNER_TYPE, owner_id: api.db.entries[0]!.id });
    expect(await screen.findByRole('button', { name: 'Files: 1 Broken tool' })).toBeInTheDocument();
  });

  it('a file beside a deduction added from the employee\'s row in the run table (T-0197)', async () => {
    const api = await setup();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: grantedPermissions(MANAGE), locale: 'en' });
    await user.click((await screen.findAllByRole('button', { name: /^Add: Deduction/ }))[0]!);
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByRole('combobox', { name: /^Type/ }), 'Broken tool');
    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '50');
    fireEvent.change(await within(dialog).findByTestId('attachments-file'), { target: { files: [pdf()] } });
    await within(dialog).findByText('Uploads after saving');
    await user.click(within(dialog).getByRole('button', { name: /^Save/ }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.db.entries).toHaveLength(1);
    expect(api.files.files[0]?.record).toMatchObject({ owner_type: ENTRY_OWNER_TYPE, owner_id: api.db.entries[0]!.id });
  });

  it('says who can open the files before one is chosen', async () => {
    const api = await setup();
    const { dialog } = await fillDeduction(api);
    expect(within(dialog).getByText(/Everyone in the company who may view payroll runs can open these files, not only HR. The employee doesn't see them./)).toBeInTheDocument();
  });

  it('a file that failed the check while the other one was on its way is counted apart', async () => {
    const upload = heldUpload();
    let sent = 0;
    // The first file goes through at once, the second one is held.
    const second = http.put('*/v1/files/:id/content', async () => (++sent > 1 ? void (await upload.gate) : undefined));
    const api = await setup({ files: createFilesDb({ checks: 0 }), extra: [second] });
    const { user, dialog, save } = await fillDeduction(api, ['harmful.pdf', 'fine.pdf']);
    await user.click(save);
    expect(await within(dialog).findByText('Harmful file', {}, { timeout: 5000 })).toBeInTheDocument();
    upload.release();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await screen.findByRole('button', { name: "Files: 1 Files that can't be opened: 1 Broken tool" })).toBeInTheDocument();
  });

  it('storage down: the entry is saved once, the dialog says so, and the file can be sent again', async () => {
    const api = await setup({ files: createFilesDb({ storageOff: true }) });
    const { user, dialog, save } = await fillDeduction(api);
    await user.click(save);
    expect(await within(dialog).findByText(/The item is saved, but not every file was uploaded/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'Cancel' })).toBeNull();

    api.files.storageOff = false;
    await user.click(within(dialog).getAllByRole('button', { name: /^Try again/ })[0]!);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.db.entries).toHaveLength(1);
    expect(api.files.files).toHaveLength(1);
  });

  it('finishing without the file keeps the entry', async () => {
    const api = await setup({ files: createFilesDb({ storageOff: true }) });
    const { user, dialog, save } = await fillDeduction(api);
    await user.click(save);
    await within(dialog).findByText(/not every file was uploaded/);
    await user.click(within(dialog).getByRole('button', { name: 'Done' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await screen.findByRole('button', { name: 'Add a file Broken tool' })).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(1);
  });

  it('a refused entry sends no file and keeps it chosen', async () => {
    const api = await setup();
    const { user, dialog, save } = await fillDeduction(api);
    api.run.status = 'REVIEWED';
    await user.click(save);
    expect(await within(dialog).findByText(/the item wasn't saved/)).toBeInTheDocument();
    expect(within(dialog).getByText('Uploads after saving')).toBeInTheDocument();
    expect(api.files.files).toHaveLength(0);
  });
});

describe('the files of a saved entry', () => {
  const fileOn = (api: Setup, files: FilesDb = api.files) => seedFile(files, ENTRY_OWNER_TYPE, api.db.entries[0]!.id, { name: 'fine.pdf' });

  it('an open run: add later from the list, and the count follows', async () => {
    const api = await setup({ withEntry: true });
    const { user } = await openEntries(api);
    const button = await screen.findByRole('button', { name: /^Add a file Traffic fine/ });
    await user.click(button);
    const dialog = await screen.findByRole('dialog', { name: 'Files of “Traffic fine”' });
    fireEvent.change(await within(dialog).findByTestId('attachments-file'), { target: { files: [pdf()] } });
    expect(await within(dialog).findByText('Being checked')).toBeInTheDocument();
    await user.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]!);
    const counted = await screen.findByRole('button', { name: /^Files: 1 Traffic fine/ });
    expect(counted).toHaveFocus();
  });

  it.each<RunStatus>(['REVIEWED', 'APPROVED', 'LOCKED'])('a run that is %s: the file opens, and nothing changes it', async (status) => {
    const api = await setup({ withEntry: true });
    fileOn(api);
    api.run.status = status;
    const { user } = await openEntries(api);
    await user.click(await screen.findByRole('button', { name: /^Files: 1 Traffic fine/ }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByRole('button', { name: 'Open fine.pdf' })).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: /Remove/ })).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Choose files' })).toBeNull();
  });

  it('who may only read opens files too; an entry without one offers nothing', async () => {
    const api = await setup({ withEntry: true });
    const view = await openEntries(api, READ);
    expect(await screen.findByRole('row', { name: /Traffic fine/ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Add a file/ })).toBeNull();
    view.unmount();
    fileOn(api);
    const { user } = await openEntries(api, READ);
    await user.click(await screen.findByRole('button', { name: /^Files: 1/ }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByRole('button', { name: 'Open fine.pdf' })).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: /Remove/ })).toBeNull();
  });

  it('files nobody can open are named in the cell, and the files window says which', async () => {
    const api = await setup({ withEntry: true });
    for (const [name, status] of [['harmful.pdf', 'INFECTED'], ['unclear.pdf', 'SCAN_FAILED']] as const) {
      seedFile(api.files, ENTRY_OWNER_TYPE, api.db.entries[0]!.id, { name, status });
    }
    const { user } = await openEntries(api);
    expect(await screen.findByRole('button', { name: /^Files that can't be opened: 2 Traffic fine/ })).toBeVisible();
    expect(screen.queryByRole('button', { name: /^(Files:|Add a file)/ })).toBeNull();
    await user.click(screen.getByRole('button', { name: /^Files that can't be opened: 2/ }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Harmful file')).toBeInTheDocument();
    expect(within(dialog).getByText('Could not be checked')).toBeInTheDocument();
  });

  it('a locked run: the cell still names them, but nothing can be checked or removed', async () => {
    const api = await setup({ withEntry: true });
    fileOn(api);
    seedFile(api.files, ENTRY_OWNER_TYPE, api.db.entries[0]!.id, { name: 'unclear.pdf', status: 'SCAN_FAILED' });
    api.run.status = 'LOCKED';
    const { user } = await openEntries(api);
    await user.click(await screen.findByRole('button', { name: /^Files: 1 Files that can't be opened: 1/ }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Could not be checked')).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: /^(Check again|Remove)/ })).toBeNull();
  });

  it('deleting the entry says that its files go too', async () => {
    const api = await setup({ withEntry: true });
    const file = fileOn(api);
    const { user } = await openEntries(api);
    await user.click(await screen.findByRole('button', { name: /^Delete (?!the run)/ }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/Its files are removed with it/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(api.db.entries).toHaveLength(0));
    expect(file.status).toBe('REMOVED');
  });

  it('in Arabic', async () => {
    const api = await setup({ withEntry: true });
    fileOn(api);
    api.run.status = 'LOCKED';
    const { user } = await openEntries(api, MANAGE, 'ar');
    await user.click(await screen.findByRole('button', { name: /^الملفات: 1/ }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/يمكن فتح الملفات، ولا يمكن تغييرها في هذه المرحلة\./)).toBeInTheDocument();
    expect(within(dialog).getByText(/كل من لديه صلاحية عرض مسيرات الرواتب في الشركة، وليس الموارد البشرية وحدها\. ولا يراها الموظف\./)).toBeInTheDocument();
  });

  it('a read that fails leaves the table as it is', async () => {
    let reads = 0;
    const broken = http.get('*/v1/payroll/runs/:runId/entries', () =>
      ++reads > 1 ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'mock', request_id: null, details: [] } }, { status: 500 }) : undefined,
    );
    const api = await setup({ withEntry: true, extra: [broken] });
    const { user } = await openEntries(api);
    await user.click(await screen.findByRole('button', { name: /^Add a file/ }));
    await user.click(within(await screen.findByRole('dialog')).getAllByRole('button', { name: 'Close' })[0]!);
    await waitFor(() => expect(reads).toBe(2));
    expect(screen.getByRole('button', { name: /^Add a file/ })).toBeInTheDocument();
  });
});
