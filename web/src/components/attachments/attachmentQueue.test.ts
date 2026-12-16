import { createHash } from 'node:crypto';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type ApiFailure, type CallOutcome, NETWORK_FAILURE } from '@/lib/apiResult';
import { AttachmentQueue, POLL_SECONDS } from './attachmentQueue';
import { MAX_FILE_BYTES, checkFile } from './fileRules';
import type { FileRecord, FilesApi, NewFileInput } from './filesApi';

const OWNER = '0a000000-0000-4000-8000-000000000001';
const PDF = '%PDF-1.7 synthetic';
const pdf = (name = 'receipt.pdf', body = PDF) => new File([body], name, { type: 'application/pdf' });
/** SHA-256 of `PDF`, as the server keeps it. */
const PDF_SHA = createHash('sha256').update(PDF).digest('hex');
const declared = (name = 'receipt.pdf', sha256 = PDF_SHA): NewFileInput => ({
  owner_type: 'synthetic_record',
  owner_id: OWNER,
  file_name: name,
  content_type: 'application/pdf',
  size_bytes: PDF.length,
  sha256,
});
const failure = (code: string, detail?: string): ApiFailure => ({
  kind: code === 'FORBIDDEN' ? 'denied' : 'error',
  code,
  requestId: null,
  details: detail ? [{ field: 'x', code: detail }] : [],
});
const no = (problem: ApiFailure): CallOutcome<never> => ({ ok: false, failure: problem });

/** A server that keeps its own records; a test changes one answer at a time. */
function server() {
  const records: FileRecord[] = [];
  let seq = 0;
  const register = (input: NewFileInput): FileRecord => {
    const { owner_type, owner_id, file_name, content_type, size_bytes, sha256 } = input;
    const record: FileRecord = {
      owner_type,
      owner_id,
      file_name,
      content_type,
      size_bytes,
      sha256,
      id: `f-${++seq}`,
      status: 'AWAITING_UPLOAD',
      uploaded_by_membership_id: 'm',
      uploaded_at: null,
      created_at: '2026-12-01T00:00:00Z',
    };
    records.push(record);
    return record;
  };
  const receive = (id: string): CallOutcome<FileRecord> => {
    const record = records.find((r) => r.id === id);
    if (!record) return no(failure('NOT_FOUND'));
    if (record.status !== 'AWAITING_UPLOAD') return no(failure('CONFLICT', 'ALREADY_UPLOADED'));
    record.status = 'QUARANTINED';
    return { ok: true, data: { ...record } };
  };
  const api = {
    list: vi.fn<FilesApi['list']>(async () => ({ ok: true, data: records.map((r) => ({ ...r })) })),
    get: vi.fn<FilesApi['get']>(async (id) => {
      const record = records.find((r) => r.id === id);
      return record ? { ok: true, data: { ...record } } : no(failure('NOT_FOUND'));
    }),
    register: vi.fn<FilesApi['register']>(async (input) => ({ ok: true, data: { ...register(input) } })),
    upload: vi.fn<FilesApi['upload']>(async (id) => receive(id)),
    remove: vi.fn<FilesApi['remove']>(async (id) => {
      const index = records.findIndex((r) => r.id === id);
      if (index < 0) return no(failure('NOT_FOUND'));
      records.splice(index, 1);
      return { ok: true, data: true };
    }),
    checkAgain: vi.fn<FilesApi['checkAgain']>(async (id) => {
      const record = records.find((r) => r.id === id);
      if (!record) return no(failure('NOT_FOUND'));
      record.status = 'QUARANTINED';
      return { ok: true, data: { ...record } };
    }),
    open: vi.fn<FilesApi['open']>(async () => ({ ok: true, data: new Blob([PDF]) })),
  } satisfies FilesApi;
  return { api, records, register, receive };
}

const queues: AttachmentQueue[] = [];
afterEach(() => {
  for (const queue of queues.splice(0)) queue.stop();
});

function queueOn(setup: ReturnType<typeof server>, ownerId: string | null = OWNER) {
  const queue = new AttachmentQueue(setup.api, 'synthetic_record');
  queues.push(queue);
  queue.start(ownerId);
  const item = (index = 0) => queue.getSnapshot().items[index];
  return { ...setup, queue, item };
}

describe('attachment queue: checking again', () => {
  async function withFile(status: FileRecord['status']) {
    const setup = server();
    setup.register(declared()).status = status;
    const view = queueOn(setup);
    await vi.waitFor(() => expect(view.item()).toBeDefined());
    return { ...view, key: view.item()!.key };
  }

  it('two presses send it once; it is being checked, and it does not open', async () => {
    const { queue, api, item, key } = await withFile('SCAN_FAILED');
    const first = queue.checkAgain(key);
    expect(item()?.busy).toBe('checking_again');
    await Promise.all([first, queue.checkAgain(key)]);
    expect(api.checkAgain).toHaveBeenCalledTimes(1);
    expect(item()).toMatchObject({ state: 'checking', busy: null, problem: null });
    await queue.checkAgain(key);
    await queue.open(key);
    expect(api.checkAgain).toHaveBeenCalledTimes(1);
    expect(api.open).not.toHaveBeenCalled();
  });

  it.each(['INFECTED', 'CLEAN', 'QUARANTINED', 'AWAITING_UPLOAD'] as const)('a file in state %s is never sent', async (status) => {
    const { queue, api, key } = await withFile(status);
    await queue.checkAgain(key);
    expect(api.checkAgain).not.toHaveBeenCalled();
  });

  it.each([
    ['HARMFUL', failure('CONFLICT', 'HARMFUL'), { state: 'harmful', problem: null }],
    ['NOT_UPLOADED', failure('CONFLICT', 'NOT_UPLOADED'), { state: 'incomplete', problem: 'NOT_UPLOADED' }],
    ['RUN_NOT_OPEN', failure('CONFLICT', 'RUN_NOT_OPEN'), { state: 'check_failed', problem: 'RUN_CLOSED' }],
    ['no right', failure('FORBIDDEN'), { state: 'check_failed', problem: 'FORBIDDEN' }],
    ['a lost answer', NETWORK_FAILURE, { state: 'check_failed', problem: 'NETWORK' }],
  ])('refused: %s', async (_, refusal, expected) => {
    const { queue, api, item, key } = await withFile('SCAN_FAILED');
    api.checkAgain.mockResolvedValueOnce(no(refusal));
    await queue.checkAgain(key);
    expect(item()).toMatchObject({ ...expected, busy: null });
  });

  it('removed by somebody else meanwhile: it leaves the list', async () => {
    const { queue, records, key } = await withFile('SCAN_FAILED');
    records.length = 0;
    await queue.checkAgain(key);
    await vi.waitFor(() => expect(queue.getSnapshot().items).toHaveLength(0));
  });
});

describe('attachment queue: sending', () => {
  it('declares name, type, size and SHA-256, then sends the bytes', async () => {
    const { queue, api, item } = queueOn(server());
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    expect(api.register).toHaveBeenCalledTimes(1);
    expect(api.register).toHaveBeenCalledWith({ ...declared(), sha256: expect.stringMatching(/^[0-9a-f]{64}$/) });
    expect(api.upload).toHaveBeenCalledTimes(1);
  });

  it('waits for the record to be saved, then sends; nothing is asked before', async () => {
    const { queue, api, item } = queueOn(server(), null);
    await queue.add([pdf()]);
    expect(item()?.state).toBe('waiting');
    expect(api.list).not.toHaveBeenCalled();
    queue.stop();
    queue.start(OWNER);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
  });

  it('another record: the files of the first one are not carried over', async () => {
    const { queue, item } = queueOn(server());
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    queue.stop();
    queue.start(null);
    expect(queue.getSnapshot().items).toEqual([]);
  });

  it('sends one file at a time', async () => {
    const { queue, api, receive, item } = queueOn(server());
    let finish: () => void = () => {};
    api.upload.mockImplementationOnce((id) => new Promise((resolve) => (finish = () => resolve(receive(id)))));
    await queue.add([pdf('a.pdf'), pdf('b.pdf')]);
    await vi.waitFor(() => expect(item(0)?.state).toBe('uploading'));
    expect(item(1)?.state).toBe('waiting');
    expect(api.register).toHaveBeenCalledTimes(1);
    finish();
    await vi.waitFor(() => expect(item(1)?.state).toBe('checking'));
  });

  it('connection lost while sending: retry sends again without a second registration', async () => {
    const { queue, api, records, item } = queueOn(server());
    api.upload.mockResolvedValueOnce(no(NETWORK_FAILURE));
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()).toMatchObject({ state: 'not_uploaded', problem: 'NETWORK' }));
    queue.retry(item()?.key ?? '');
    await vi.waitFor(() => expect(item()).toMatchObject({ state: 'checking', problem: null }));
    expect(api.register).toHaveBeenCalledTimes(1);
    expect(records).toHaveLength(1);
  });

  it('all transfer places are busy (503): the file stays, and retry sends it', async () => {
    const { queue, api, item } = queueOn(server());
    api.upload.mockResolvedValueOnce(no(failure('SERVICE_UNAVAILABLE')));
    await queue.add([pdf('a.pdf'), pdf('b.pdf')]);
    await vi.waitFor(() => expect(item(1)?.state).toBe('checking'));
    expect(item(0)).toMatchObject({ state: 'not_uploaded', problem: 'SERVICE_UNAVAILABLE' });
    // Attaching as a whole still works: only this file waits.
    expect(queue.getSnapshot().load).toBe('ready');
    queue.retry(item(0)?.key ?? '');
    await vi.waitFor(() => expect(item(0)?.state).toBe('checking'));
    expect(api.register).toHaveBeenCalledTimes(2);
  });

  it('the bytes arrived but the answer was lost: retry asks first and sends nothing twice', async () => {
    const { queue, api, receive, item } = queueOn(server());
    api.upload.mockImplementationOnce(async (id) => {
      receive(id);
      return no(NETWORK_FAILURE);
    });
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('not_uploaded'));
    queue.retry(item()?.key ?? '');
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    expect(api.upload).toHaveBeenCalledTimes(1);
  });

  it('the answer of the registration was lost: retry finds it instead of registering twice', async () => {
    const { queue, api, records, register, item } = queueOn(server());
    api.register.mockImplementationOnce(async (input) => {
      register(input);
      return no(NETWORK_FAILURE);
    });
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('not_uploaded'));
    queue.retry(item()?.key ?? '');
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    expect(api.register).toHaveBeenCalledTimes(1);
    expect(records).toHaveLength(1);
    expect(queue.getSnapshot().items).toHaveLength(1);
  });

  it.each([
    ['another file of the same name and size', 'f'.repeat(64)],
    ['the file of another person, whose hash the server does not tell', undefined],
  ])('the answer of the registration was lost, and %s waits there: it is not taken over', async (_name, sha256) => {
    const setup = server();
    const { queue, api, records, register, item } = queueOn(setup);
    api.register.mockImplementationOnce(async () => {
      register(declared()).sha256 = sha256;
      return no(NETWORK_FAILURE);
    });
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('not_uploaded'));
    queue.retry(item()?.key ?? '');
    await vi.waitFor(() => expect(records).toHaveLength(2));
    await vi.waitFor(() => expect(records[1]?.status).toBe('QUARANTINED'));
    expect(records[0]?.status).toBe('AWAITING_UPLOAD');
    expect(api.remove).not.toHaveBeenCalled();
  });

  it('a different file of the same name and size does not continue an interrupted upload', async () => {
    const setup = server();
    setup.register(declared('receipt.pdf', 'f'.repeat(64)));
    const { queue, api, records } = queueOn(setup);
    await vi.waitFor(() => expect(queue.getSnapshot().load).toBe('ready'));
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(records[1]?.status).toBe('QUARANTINED'));
    expect(records[0]?.status).toBe('AWAITING_UPLOAD');
    expect(api.remove).not.toHaveBeenCalled();
  });

  it('a registration that no longer exists is replaced once', async () => {
    const { queue, api, records, item } = queueOn(server());
    api.upload.mockImplementationOnce(async () => {
      records.length = 0;
      return no(failure('NOT_FOUND'));
    });
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    expect(api.register).toHaveBeenCalledTimes(2);
  });

  it('an upload interrupted on an earlier visit goes on when the same file is chosen', async () => {
    const setup = server();
    setup.register(declared());
    const { queue, api, item } = queueOn(setup);
    await vi.waitFor(() => expect(item()?.state).toBe('incomplete'));
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    expect(api.register).not.toHaveBeenCalled();
    expect(queue.getSnapshot().items).toHaveLength(1);
  });

  it('a refusal of the bytes frees the place on the server', async () => {
    const { queue, api, records, item } = queueOn(server());
    api.upload.mockResolvedValueOnce(no(failure('UNSUPPORTED_MEDIA_TYPE', 'CONTENT_TYPE_MISMATCH')));
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()).toMatchObject({ state: 'refused', problem: 'CONTENT_TYPE_MISMATCH' }));
    await vi.waitFor(() => expect(records).toHaveLength(0));
  });

  it('cancel stops the transfer, removes the registration, and the next file goes', async () => {
    const { queue, api, records, item } = queueOn(server());
    let signal: AbortSignal | undefined;
    api.upload.mockImplementationOnce(
      (_id, _file, options) =>
        new Promise((resolve) => {
          signal = options.signal;
          options.signal.addEventListener('abort', () => resolve(no(NETWORK_FAILURE)));
        }),
    );
    await queue.add([pdf('a.pdf'), pdf('b.pdf')]);
    await vi.waitFor(() => expect(item()?.state).toBe('uploading'));
    await queue.remove(item()?.key ?? '');
    expect(signal?.aborted).toBe(true);
    await vi.waitFor(() => expect(item()).toMatchObject({ name: 'b.pdf', state: 'checking' }));
    expect(records.map((r) => r.file_name)).toEqual(['b.pdf']);
  });

  it('cancel during the registration removes what the server then holds', async () => {
    const { queue, api, records, register, item } = queueOn(server());
    let finish: () => void = () => {};
    api.register.mockImplementationOnce(
      (input) => new Promise((resolve) => (finish = () => resolve({ ok: true, data: register(input) }))),
    );
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(api.register).toHaveBeenCalled());
    await queue.remove(item()?.key ?? '');
    expect(queue.getSnapshot().items).toEqual([]);
    finish();
    await vi.waitFor(() => expect(api.remove).toHaveBeenCalled());
    await vi.waitFor(() => expect(records).toHaveLength(0));
    expect(api.upload).not.toHaveBeenCalled();
  });

  it('the eleventh file is refused; a refused file takes no place', async () => {
    const { queue, item } = queueOn(server());
    await queue.add([pdf('empty.pdf', ''), ...Array.from({ length: 11 }, (_, i) => pdf(`${i}.pdf`))]);
    const refused = queue.getSnapshot().items.filter((i) => i.state === 'refused');
    expect(refused.map((i) => i.problem)).toEqual(['EMPTY_FILE', 'TOO_MANY_FILES']);
    expect(item(11)).toMatchObject({ name: '10.pdf', problem: 'TOO_MANY_FILES' });
  });

  it('the file storage is off: the file waits, and "try again" sends it when storage is back', async () => {
    const setup = server();
    setup.api.list.mockResolvedValueOnce(no(failure('SERVICE_UNAVAILABLE')));
    const { queue, item } = queueOn(setup, null);
    await queue.add([pdf()]);
    queue.start(OWNER);
    await vi.waitFor(() => expect(queue.getSnapshot().load).toBe('off'));
    expect(item()).toMatchObject({ state: 'not_uploaded', problem: 'SERVICE_UNAVAILABLE' });
    queue.retryAll();
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
  });
});

describe('attachment queue: opening', () => {
  it.each([
    ['still being checked', failure('CONFLICT', 'BEING_CHECKED'), { state: 'checking', problem: null }],
    ['found harmful meanwhile', failure('CONFLICT', 'HARMFUL'), { state: 'harmful', problem: null }],
    ['all transfer places busy', failure('SERVICE_UNAVAILABLE'), { state: 'ready', problem: 'SERVICE_UNAVAILABLE' }],
    ['the link ran out', failure('NOT_FOUND'), { state: 'ready', problem: 'NOT_OPENED' }],
  ])('%s: nothing is saved, and the row says why', async (_name, refusal, shown) => {
    const setup = server();
    setup.register(declared()).status = 'CLEAN';
    const { queue, api, item } = queueOn(setup);
    await vi.waitFor(() => expect(item()?.state).toBe('ready'));
    api.open.mockResolvedValueOnce(no(refusal));
    await queue.open(item()?.key ?? '');
    expect(item()).toMatchObject({ ...shown, busy: null, opened: false });
  });
});

describe('attachment queue: removing', () => {
  it.each([
    ['a legal hold', failure('CONFLICT', 'LEGAL_HOLD'), 'LEGAL_HOLD'],
    ['a locked record', failure('CONFLICT', 'RUN_NOT_OPEN'), 'RUN_CLOSED'],
    ['a conflict without a known reason', failure('CONFLICT'), 'CONFLICT'],
    ['a lost connection', NETWORK_FAILURE, 'NOT_REMOVED'],
    ['no right to remove (404, but the file is still listed)', failure('NOT_FOUND'), 'NOT_REMOVED'],
  ])('%s keeps the file and says why', async (_name, refusal, problem) => {
    const { queue, api, item } = queueOn(server());
    await queue.add([pdf()]);
    await vi.waitFor(() => expect(item()?.state).toBe('checking'));
    api.remove.mockResolvedValueOnce(no(refusal));
    await queue.remove(item()?.key ?? '');
    expect(item()).toMatchObject({ state: 'checking', problem, busy: null });
  });
});

describe('attachment queue: asking for the result of the check', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('asks more and more slowly, stops, and asks again on request', async () => {
    const setup = server();
    setup.register(declared()).status = 'QUARANTINED';
    const { queue, api, item, records } = queueOn(setup);
    await vi.advanceTimersByTimeAsync(0);
    expect(api.list).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1999);
    expect(api.list).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(api.list).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(60 * 60 * 1000);
    expect(api.list).toHaveBeenCalledTimes(1 + POLL_SECONDS.length);
    expect(queue.getSnapshot().checkPaused).toBe(true);

    if (records[0]) records[0].status = 'CLEAN';
    queue.checkNow();
    await vi.advanceTimersByTimeAsync(0);
    expect(item()?.state).toBe('ready');
    await vi.advanceTimersByTimeAsync(60 * 60 * 1000);
    expect(api.list).toHaveBeenCalledTimes(2 + POLL_SECONDS.length);
  });

  it('asks nothing after the screen left', async () => {
    const setup = server();
    setup.register(declared()).status = 'QUARANTINED';
    const { queue, api } = queueOn(setup);
    await vi.advanceTimersByTimeAsync(0);
    queue.stop();
    await vi.advanceTimersByTimeAsync(60 * 60 * 1000);
    expect(api.list).toHaveBeenCalledTimes(1);
  });
});

describe('checks before a file is sent', () => {
  it.each<[string, File, string]>([
    ['another type', new File(['PK'], 'sheet.xlsx'), 'TYPE_NOT_ALLOWED'],
    ['no extension', new File([PDF], 'receipt'), 'TYPE_NOT_ALLOWED'],
    ['one byte too many', new File([new Uint8Array(MAX_FILE_BYTES + 1)], 'big.pdf'), 'FILE_TOO_LARGE'],
    ['nothing in it', new File([], 'empty.png'), 'EMPTY_FILE'],
    ['a direction override that hides the extension', new File([PDF], 'a‮gpj.pdf'), 'INVALID_NAME'],
    ['a name that is too long', new File([PDF], `${'a'.repeat(200)}.pdf`), 'INVALID_NAME'],
    ['a PDF named as a photo', new File([PDF], 'photo.jpg'), 'EXTENSION_MISMATCH'],
    ['text named as a PDF', new File(['hello world'], 'letter.pdf'), 'CONTENT_TYPE_MISMATCH'],
  ])('refuses %s', async (_name, file, problem) => {
    expect(await checkFile(file)).toEqual({ ok: false, problem });
  });

  it.each<[string, number[], string]>([
    ['إيصال.PDF', [0x25, 0x50, 0x44, 0x46], 'application/pdf'],
    ['scan.jpeg', [0xff, 0xd8, 0xff, 0xe0], 'image/jpeg'],
    ['screen.png', [0x89, 0x50, 0x4e, 0x47], 'image/png'],
  ])('accepts %s and reads the type from the bytes', async (name, bytes, contentType) => {
    expect(await checkFile(new File([new Uint8Array(bytes)], name))).toEqual({ ok: true, contentType });
  });
});
