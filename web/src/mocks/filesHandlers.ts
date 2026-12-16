import { http, HttpResponse, type RequestHandler } from 'msw';
import type { FileRecord, NewFileInput } from '@/components/attachments/filesApi';
import { MAX_FILES, MAX_FILE_BYTES } from '@/components/attachments/fileRules';

/**
 * `/v1/files/*` (T-0111 F1: `backend/crates/files`, `routes/files.rs`), with the server's refusals in its order.
 * Where the real safety check looks at the bytes, this one looks at the NAME: a name with `harmful` is refused as
 * harmful, one with `unclear` cannot be checked (while `scannerDown`), anything else becomes ready. Synthetic data only.
 */
interface MockFile {
  record: FileRecord;
  sha256: string;
  bytes: ArrayBuffer | null;
  /** How often the screen still sees "being checked". */
  checksLeft: number;
}

/** What the module that owns a record says to an action on its files; null = allowed. */
export type FileDecision = { status: 403 | 404 | 409; field?: string; code?: string } | null;
export type FileAction = 'open' | 'attach' | 'remove' | 'check';

export interface FilesDb {
  /** By `owner_type`: the module's answer (T-0208). A type without one allows everything. */
  modules: Record<string, (ownerId: string, action: FileAction) => FileDecision>;
  files: MockFile[];
  links: Map<string, { fileId: string; expiresAt: number }>;
  /** No file storage on this server: every call answers 503. */
  storageOff: boolean;
  /** Records whose state forbids a change (a locked month), by `owner_id`. */
  closed: Set<string>;
  /** Records the person may not see, by `owner_id`. */
  hidden: Set<string>;
  /** Lists a file stays "being checked" for after it arrived; `Infinity` = for ever. */
  checks: number;
  /** The scanner does not answer: names with `unclear` cannot be checked. Off: checked again, they pass. */
  scannerDown: boolean;
  seq: number;
}

export function createFilesDb(overrides: Partial<FilesDb> = {}): FilesDb {
  return {
    modules: {},
    files: [],
    links: new Map(),
    storageOff: false,
    closed: new Set(),
    hidden: new Set(),
    checks: 1,
    scannerDown: true,
    seq: 0,
    ...overrides,
  };
}

const ME = '44444444-4444-4444-8444-444444444444';
const LINK_MS = 60_000;
const ACCEPTED: Readonly<Record<string, readonly string[]>> = {
  'application/pdf': ['pdf'],
  'image/jpeg': ['jpg', 'jpeg'],
  'image/png': ['png'],
};
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

/** A file that is already there (tests, demo data). */
export function seedFile(
  db: FilesDb,
  ownerType: string,
  ownerId: string,
  { name = 'sample.pdf', status = 'CLEAN' as FileRecord['status'], size = 2048 } = {},
): FileRecord {
  const extension = name.split('.').pop()?.toLowerCase() ?? '';
  const record: FileRecord = {
    id: uuid('f1000000', ++db.seq),
    owner_type: ownerType,
    owner_id: ownerId,
    file_name: name,
    content_type: Object.keys(ACCEPTED).find((type) => ACCEPTED[type]?.includes(extension)) ?? 'application/pdf',
    size_bytes: size,
    status,
    uploaded_by_membership_id: ME,
    uploaded_at: status === 'AWAITING_UPLOAD' ? null : '2026-12-01T07:00:00Z',
    created_at: '2026-12-01T07:00:00Z',
  };
  db.files.push({ record, sha256: '', bytes: new TextEncoder().encode('%PDF-1.7 synthetic').buffer, checksLeft: db.checks });
  return record;
}

/**
 * A record is sent with these files (`files::lifecycle::set_of_record`): unsent ones move to it, its others are
 * removed. Returns why files cannot go; then nothing changed.
 */
export function takeFiles(db: FilesDb, ownerType: string, ownerId: string, ids: readonly string[]): Array<{ id: string; code: string }> {
  const reasons: Partial<Record<FileRecord['status'], string>> = {
    AWAITING_UPLOAD: 'NOT_UPLOADED',
    INFECTED: 'HARMFUL',
    SCAN_FAILED: 'CHECK_FAILED',
    REMOVED: 'NOT_FOUND',
  };
  const of = (id: string) => db.files.find(({ record }) => record.id === id)?.record;
  const refused = ids.flatMap((id) => {
    const record = of(id);
    const reachable = record && (record.owner_type === 'unsent' || (record.owner_type === ownerType && record.owner_id === ownerId));
    const code = reachable ? reasons[record.status] : 'NOT_FOUND';
    return code ? [{ id, code }] : [];
  });
  if (refused.length > 0) return refused;
  for (const { record } of db.files) {
    if (ids.includes(record.id)) Object.assign(record, { owner_type: ownerType, owner_id: ownerId });
    else if (record.owner_type === ownerType && record.owner_id === ownerId) record.status = 'REMOVED';
  }
  return [];
}

/** The two counts a record carries, as its module fills them (T-0208). */
export function fileCounts(db: FilesDb | undefined, ownerType: string, ownerId: string) {
  const states = (db?.files ?? []).filter(({ record }) => record.owner_type === ownerType && record.owner_id === ownerId).map(({ record }) => record.status);
  return {
    file_count: states.filter((state) => state === 'CLEAN' || state === 'QUARANTINED').length,
    unusable_file_count: states.filter((state) => state === 'INFECTED' || state === 'SCAN_FAILED').length,
  };
}

function refuse(status: number, code: string, field?: string, reason?: string) {
  const details = field && reason ? [{ field, code: reason }] : [];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: null, details } }, { status });
}

const hex = (buffer: ArrayBuffer) =>
  Array.from(new Uint8Array(buffer), (byte) => byte.toString(16).padStart(2, '0')).join('');

/** One look of the safety check at every file that waits for it. */
function check(db: FilesDb): void {
  for (const file of db.files) {
    if (file.record.status !== 'QUARANTINED') continue;
    if (file.checksLeft > 0) file.checksLeft -= 1;
    else if (file.record.file_name.includes('harmful')) file.record.status = 'INFECTED';
    else file.record.status = db.scannerDown && file.record.file_name.includes('unclear') ? 'SCAN_FAILED' : 'CLEAN';
  }
}

export function createFilesHandlers(db: FilesDb): RequestHandler[] {
  const off = () => refuse(503, 'SERVICE_UNAVAILABLE');
  const ask = (record: { owner_type: string; owner_id: string }, action: FileAction) => {
    const no = db.modules[record.owner_type]?.(record.owner_id, action);
    return no ? refuse(no.status, no.status === 403 ? 'FORBIDDEN' : no.status === 404 ? 'NOT_FOUND' : 'CONFLICT', no.field, no.code) : null;
  };
  const find = (id: unknown) =>
    db.files.find(({ record }) => record.id === id && record.status !== 'REMOVED' && !db.hidden.has(record.owner_id));
  return [
    http.get('*/v1/files', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const ownerId = query.get('owner_id') ?? '';
      if (db.storageOff) return off();
      if (db.hidden.has(ownerId)) return refuse(403, 'FORBIDDEN');
      const no = ask({ owner_type: query.get('owner_type') ?? '', owner_id: ownerId }, 'open');
      if (no) return no;
      check(db);
      const items = db.files
        .map(({ record }) => record)
        .filter((r) => r.owner_type === query.get('owner_type') && r.owner_id === ownerId && r.status !== 'REMOVED');
      return HttpResponse.json({ items });
    }),
    http.post('*/v1/files', async ({ request }) => {
      if (db.storageOff) return off();
      const input = (await request.json()) as NewFileInput;
      const extensions = ACCEPTED[input.content_type];
      if (!extensions) return refuse(415, 'UNSUPPORTED_MEDIA_TYPE', 'content_type', 'TYPE_NOT_ALLOWED');
      if (input.size_bytes > MAX_FILE_BYTES) return refuse(413, 'PAYLOAD_TOO_LARGE', 'size_bytes', 'FILE_TOO_LARGE');
      if (input.size_bytes < 1) return refuse(400, 'VALIDATION_FAILED', 'size_bytes', 'EMPTY_FILE');
      if (!extensions.includes(input.file_name.split('.').pop()?.toLowerCase() ?? '')) {
        return refuse(400, 'VALIDATION_FAILED', 'file_name', 'EXTENSION_MISMATCH');
      }
      if (!/^[0-9a-f]{64}$/.test(input.sha256)) return refuse(400, 'VALIDATION_FAILED', 'sha256', 'INVALID_FORMAT');
      if (db.hidden.has(input.owner_id)) return refuse(403, 'FORBIDDEN');
      if (db.closed.has(input.owner_id)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      const no = ask(input, 'attach');
      if (no) return no;
      const held = db.files.filter(({ record }) => record.owner_id === input.owner_id && record.status !== 'REMOVED');
      if (held.length >= MAX_FILES) return refuse(409, 'CONFLICT', 'owner_id', 'TOO_MANY_FILES');
      const record = seedFile(db, input.owner_type, input.owner_id, {
        name: input.file_name,
        status: 'AWAITING_UPLOAD',
        size: input.size_bytes,
      });
      record.sha256 = input.sha256;
      Object.assign(db.files.at(-1) ?? {}, { sha256: input.sha256, bytes: null });
      return HttpResponse.json(record, { status: 201 });
    }),
    http.get('*/v1/files/links/:token', ({ params }) => {
      if (db.storageOff) return off();
      const link = db.links.get(String(params.token));
      const file = link && link.expiresAt > Date.now() ? find(link.fileId) : undefined;
      if (!file?.bytes) return refuse(404, 'NOT_FOUND');
      return new HttpResponse(file.bytes, { headers: { 'Content-Type': file.record.content_type, 'Cache-Control': 'private, no-store' } });
    }),
    http.get('*/v1/files/:id', ({ params }) => {
      if (db.storageOff) return off();
      const file = find(params.id);
      return file ? HttpResponse.json(file.record) : refuse(404, 'NOT_FOUND');
    }),
    http.delete('*/v1/files/:id', ({ params }) => {
      if (db.storageOff) return off();
      const file = find(params.id);
      if (!file) return refuse(404, 'NOT_FOUND');
      if (db.closed.has(file.record.owner_id)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      const no = ask(file.record, 'remove');
      if (no) return no;
      file.record.status = 'REMOVED';
      return new HttpResponse(null, { status: 204 });
    }),
    http.put('*/v1/files/:id/content', async ({ params, request }) => {
      if (db.storageOff) return off();
      const file = find(params.id);
      if (!file) return refuse(404, 'NOT_FOUND');
      if (db.closed.has(file.record.owner_id)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      if (file.record.status !== 'AWAITING_UPLOAD') return refuse(409, 'CONFLICT', 'status', 'ALREADY_UPLOADED');
      const bytes = await request.arrayBuffer();
      if (bytes.byteLength !== file.record.size_bytes) return refuse(400, 'VALIDATION_FAILED', 'content', 'SIZE_MISMATCH');
      if (hex(await crypto.subtle.digest('SHA-256', bytes)) !== file.sha256) {
        return refuse(400, 'VALIDATION_FAILED', 'content', 'CHECKSUM_MISMATCH');
      }
      file.bytes = bytes;
      delete file.record.sha256;
      Object.assign(file.record, { status: 'QUARANTINED', uploaded_at: new Date().toISOString() });
      return HttpResponse.json(file.record);
    }),
    http.post('*/v1/files/:id/check', ({ params }) => {
      if (db.storageOff) return off();
      const file = find(params.id);
      if (!file) return refuse(404, 'NOT_FOUND');
      if (db.closed.has(file.record.owner_id)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      if (file.record.status === 'INFECTED') return refuse(409, 'CONFLICT', 'status', 'HARMFUL');
      if (file.record.status === 'AWAITING_UPLOAD') return refuse(409, 'CONFLICT', 'status', 'NOT_UPLOADED');
      if (file.record.status === 'SCAN_FAILED') {
        file.record.status = 'QUARANTINED';
        file.checksLeft = db.checks;
      }
      return HttpResponse.json(file.record);
    }),
    http.post('*/v1/files/:id/links', ({ params }) => {
      if (db.storageOff) return off();
      const file = find(params.id);
      if (!file) return refuse(404, 'NOT_FOUND');
      const reasons: Partial<Record<FileRecord['status'], string>> = {
        AWAITING_UPLOAD: 'NOT_UPLOADED',
        QUARANTINED: 'BEING_CHECKED',
        INFECTED: 'HARMFUL',
        SCAN_FAILED: 'CHECK_FAILED',
      };
      const reason = reasons[file.record.status];
      if (reason) return refuse(409, 'CONFLICT', 'status', reason);
      const token = `synthetic-link-${++db.seq}`;
      const expiresAt = Date.now() + LINK_MS;
      db.links.set(token, { fileId: file.record.id, expiresAt });
      return HttpResponse.json(
        { url: `/v1/files/links/${token}`, expires_at: new Date(expiresAt).toISOString() },
        { status: 201 },
      );
    }),
  ];
}
