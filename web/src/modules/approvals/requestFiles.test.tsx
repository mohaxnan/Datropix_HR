import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MOCK_ME, createApprovalsDb, createApprovalsHandlers, linkRequestFiles, seedFileField, submitMockRequest } from '@/mocks/approvalsHandlers';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { asApiObject } from './approvalsTypes';
import { type FilesValue, newFieldDraft, serverAnswerErrors, toAnswers, validateFieldDraft } from './designer/formModel';
import { RequestTypeDesigner } from './designer/RequestTypeDesigner';
import { RequestDetailPage } from './RequestDetailPage';
import { RequestFormPage } from './RequestFormPage';

vi.setConfig({ testTimeout: 20_000 });

const SESSION = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME })));

/** The company's "General HR request" with a required file field for two files. */
function mockApi() {
  const db = createApprovalsDb({ withRequests: false });
  const files = createFilesDb({ checks: 0 });
  linkRequestFiles(db, files);
  const field = seedFileField(db, 'c_seed0001');
  const client = createMockApiClient([SESSION, ...createFilesHandlers(files), ...createApprovalsHandlers(db)]);
  return { db, files, field, client };
}

const pdf = (name: string) => new File(['%PDF-1.7 synthetic'], name, { type: 'application/pdf' });
const choose = async (files: File[], box: HTMLElement | null = null) => {
  const input = box ? within(box).getByTestId('attachments-file') : await screen.findByTestId('attachments-file');
  fireEvent.change(input, { target: { files } });
};
const en = (ui: ReactNode, client: ReturnType<typeof mockApi>['client']) => renderScreen(ui, { client, locale: 'en' });

beforeEach(() => {
  window.history.replaceState(null, '', '/requests/new/c_seed0001');
});

async function fillRest(user: ReturnType<typeof renderScreen>['user']) {
  const topic = await screen.findByLabelText(/^Subject/);
  await user.selectOptions(topic, within(topic).getAllByRole('option')[1]!);
  await user.type(screen.getByLabelText(/^Details/), 'Synthetic text');
}

describe('a file in a request form (T-0208)', () => {
  it('is required before sending, goes first, and belongs to the request afterwards', async () => {
    const { db, files, field, client } = mockApi();
    const { user } = en(<RequestFormPage code="c_seed0001" />, client);
    await fillRest(user);
    const box = await screen.findByRole('group', { name: /^Supporting paper/ });
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    expect(await within(box).findByText('Attach a file.')).toBeInTheDocument();
    await waitFor(() => expect(box).toHaveFocus());

    await choose([pdf('letter.pdf')]);
    expect(await within(box).findByText('Being checked')).toBeInTheDocument();
    expect(within(box).queryByText('Attach a file.')).toBeNull();
    expect(files.files[0]!.record.owner_type).toBe('unsent');

    await user.click(screen.getByRole('button', { name: 'Review request' }));
    expect(await screen.findByRole('heading', { name: 'Review request' })).toBeInTheDocument();
    expect(screen.getByText('letter.pdf')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.requests).toHaveLength(1));
    const request = db.requests[0]!;
    const { id } = files.files[0]!.record;
    expect(request.answers).toMatchObject({ [field.key!]: [id] });
    expect(files.files[0]!.record).toMatchObject({ owner_type: 'approval_request', owner_id: request.id });
  });

  it('is kept as written when the server refuses the file, and says which', async () => {
    const { db, files, client } = mockApi();
    const { user } = en(<RequestFormPage code="c_seed0001" />, client);
    await fillRest(user);
    await choose([pdf('letter.pdf')]);
    await screen.findByText('Being checked');
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    await screen.findByRole('heading', { name: 'Review request' });
    files.files[0]!.record.status = 'INFECTED';
    await user.click(screen.getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Harmful file')).toBeInTheDocument();
    expect(screen.getByLabelText(/^Details/)).toHaveValue('Synthetic text');
    expect(db.requests).toHaveLength(0);
    // Pressed again without removing it: the reason stands under the field.
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    expect(await screen.findByText(/is harmful or could not be checked/)).toBeInTheDocument();
  });

  it('a returned request: one file stays out, a new one goes in, and only sending changes anything', async () => {
    const { db, files, field, client } = mockApi();
    const sent = ['old.pdf', 'wrong.pdf'].map((name) => seedFile(files, 'unsent', '0a000000-0000-4000-8000-000000000009', { name }));
    const request = submitMockRequest(
      db,
      MOCK_ME,
      {
        request_type_code: 'c_seed0001',
        answers: asApiObject({ f1: 'o1', f2: 'Synthetic text', [field.key!]: sent.map((file) => file.id) }),
      },
      '2026-12-10T08:00:00Z',
    );
    Object.assign(request, { status: 'RETURNED', current_step: null });
    const { user } = en(<SessionProvider><RequestDetailPage id={request.id} /></SessionProvider>, client);
    // On the request itself the files can be opened, by their names and never by an id.
    expect(await screen.findByRole('button', { name: 'Open old.pdf' })).toBeInTheDocument();
    expect(document.body.textContent).not.toContain(sent[0]!.id);

    await user.click(screen.getByRole('button', { name: 'Edit and resubmit' }));
    const dialog = await screen.findByRole('dialog');
    // Both places are taken: no control for new files yet.
    const before = await within(dialog).findByRole('group', { name: 'Supporting paper: files sent before' });
    expect(within(dialog).queryByTestId('attachments-file')).toBeNull();
    await user.click(await within(before).findByRole('button', { name: 'Remove wrong.pdf' }));
    await user.click(within(before).getByRole('button', { name: 'Yes, remove it' }));
    expect(within(before).queryByText('wrong.pdf')).toBeNull();
    expect(files.files.every(({ record }) => record.status === 'CLEAN')).toBe(true);

    const fresh = await within(dialog).findByRole('group', { name: 'Supporting paper: new files' });
    await choose([pdf('right.pdf')], fresh);
    await within(fresh).findByText('Being checked');
    await user.click(within(dialog).getByRole('button', { name: 'Submit request' }));
    await waitFor(() => expect(request.status).toBe('IN_APPROVAL'));
    const byName = (name: string) => files.files.find(({ record }) => record.file_name === name)!.record;
    expect(request.answers).toMatchObject({ [field.key!]: [byName('old.pdf').id, byName('right.pdf').id] });
    expect(byName('wrong.pdf').status).toBe('REMOVED');
    expect(byName('right.pdf')).toMatchObject({ owner_type: 'approval_request', owner_id: request.id });
  });
});

describe('the rules of a file field', () => {
  const field = { key: 'f1', field_type: 'ATTACHMENT' as const, label_ar: 'م', label_en: 'P', required: true, max_files: 2 };
  const value = (files: FilesValue['files'], kept: string[] = []): FilesValue => ({ owner: 'o', files, kept });
  const check = (one: FilesValue) => toAnswers([field], { f1: one }, '2026-12-11');

  it('sends what stays and what is new, and waits for what is on its way', () => {
    expect(check(value([{ id: 'b', name: 'b.pdf', state: 'checking' }], ['a']))).toEqual({ answers: { f1: ['a', 'b'] }, errors: {} });
    expect(check(value([])).errors).toEqual({ f1: 'approvals:rd.answer.files_required' });
    expect(check(value([{ id: null, name: 'b.pdf', state: 'uploading' }], ['a'])).errors).toEqual({ f1: 'approvals:rd.answer.files_uploading' });
    expect(check(value([{ id: 'b', name: 'b.pdf', state: 'check_failed' }])).errors).toEqual({ f1: 'approvals:rd.answer.files_unusable' });
    const ready = (id: string) => ({ id, name: id, state: 'ready' as const });
    expect(check(value([ready('b'), ready('c')], ['a'])).errors).toEqual({ f1: 'approvals:rd.answer.files_over_limit' });
    expect(serverAnswerErrors([{ field: 'answers.f1', code: 'NOT_FOUND' }], 'answers', [field])).toEqual({ f1: 'approvals:rd.answer.files_gone' });
  });

  it('takes 1 to 10 files, all fields of the form together', () => {
    const draft = { ...newFieldDraft('ATTACHMENT'), label_ar: 'م', label_en: 'P' };
    expect(validateFieldDraft(draft, []).field).toMatchObject({ max_files: 1 });
    expect(validateFieldDraft({ ...draft, max_files: '٤' }, [], 6).field).toMatchObject({ max_files: 4 });
    expect(validateFieldDraft({ ...draft, max_files: '5' }, [], 6).errors.max_files).toBeDefined();
  });
});

describe('the designer', () => {
  it('offers a file field in a company type and says who opens the files', async () => {
    const { db, client } = mockApi();
    const type = db.types.find((one) => one.code === 'c_seed0002')!;
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = en(<RequestTypeDesigner id={type.id} />, client);
    await user.click(await screen.findByRole('button', { name: 'Add field' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Attachment' }));
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByText(/Everyone who sees the answers can open the file/)).toBeInTheDocument();
    await user.type(within(drawer).getByLabelText(/Label in Arabic|Arabic label/), 'إيصال');
    await user.type(within(drawer).getByLabelText(/Label in English|English label/), 'Receipt');
    await user.click(within(drawer).getByRole('button', { name: 'Add field' }));
    // The preview shows what it is and uploads nothing.
    expect((await screen.findAllByText('Receipt')).length).toBeGreaterThan(0);
    expect(screen.queryByTestId('attachments-file')).toBeNull();
  });

  it('does not offer it in a built-in type', async () => {
    const { db, client } = mockApi();
    const type = db.types.find((one) => one.module)!;
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = en(<RequestTypeDesigner id={type.id} />, client);
    await user.click(await screen.findByRole('button', { name: 'Add field' }));
    expect(await screen.findByRole('menuitem', { name: 'Employee' })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: 'Attachment' })).toBeNull();
  });
});
