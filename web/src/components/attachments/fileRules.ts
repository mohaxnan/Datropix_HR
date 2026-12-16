// What may be attached, checked before a byte is sent. The same rules, in the same order, as the server
// (`backend/crates/files/src/content.rs`), so a refusal here and a refusal there read the same.
import type { ApiFailure } from '@/lib/apiResult';

export const MAX_FILE_BYTES = 10 * 1024 * 1024;
export const MAX_FILES = 10;
const MAX_NAME_CHARS = 200;

const EXTENSIONS: Readonly<Record<string, string>> = {
  pdf: 'application/pdf',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
};

/** For the file picker. An iPhone turns its own photo format into JPEG when only these are accepted. */
export const ACCEPT = '.pdf,.jpg,.jpeg,.png,application/pdf,image/jpeg,image/png';
export const ACCEPT_PHOTO = 'image/jpeg,image/png';

/** Every reason the control explains; the sentence is `attachments:problem.<code>`. */
export const PROBLEMS = [
  'EMPTY_FILE',
  'FILE_TOO_LARGE',
  'TYPE_NOT_ALLOWED',
  'INVALID_NAME',
  'EXTENSION_MISMATCH',
  'CONTENT_TYPE_MISMATCH',
  'TOO_MANY_FILES',
  'UNREADABLE',
  'INSECURE',
  'DAMAGED',
  'NETWORK',
  'SERVICE_UNAVAILABLE',
  'SESSION',
  'FORBIDDEN',
  'RUN_CLOSED',
  'RECORD_CLOSED',
  'OWN_RECORD',
  'TOO_MANY_UNSENT',
  'NOT_UPLOADED',
  'CONFLICT',
  'LEGAL_HOLD',
  'NOT_REMOVED',
  'NOT_OPENED',
  'OTHER',
] as const;
export type Problem = (typeof PROBLEMS)[number];

const DETAIL_PROBLEMS: Readonly<Record<string, Problem>> = {
  EMPTY_FILE: 'EMPTY_FILE',
  FILE_TOO_LARGE: 'FILE_TOO_LARGE',
  TYPE_NOT_ALLOWED: 'TYPE_NOT_ALLOWED',
  INVALID_NAME: 'INVALID_NAME',
  EXTENSION_MISMATCH: 'EXTENSION_MISMATCH',
  CONTENT_TYPE_MISMATCH: 'CONTENT_TYPE_MISMATCH',
  TOO_MANY_FILES: 'TOO_MANY_FILES',
  SIZE_MISMATCH: 'DAMAGED',
  CHECKSUM_MISMATCH: 'DAMAGED',
  LEGAL_HOLD: 'LEGAL_HOLD',
  // The owning module's reason why its record takes no change. Payroll: the run was sent for approval or locked.
  RUN_NOT_OPEN: 'RUN_CLOSED',
  // A refused or withdrawn leave, a closed loan, a move that was not done (T-0208).
  REQUEST_CLOSED: 'RECORD_CLOSED',
  LOAN_CLOSED: 'RECORD_CLOSED',
  CHANGE_CLOSED: 'RECORD_CLOSED',
  OWN_RECORD: 'OWN_RECORD',
  TOO_MANY_UNSENT: 'TOO_MANY_UNSENT',
  // Checking again a file whose bytes never came.
  NOT_UPLOADED: 'NOT_UPLOADED',
};

const CODE_PROBLEMS: Readonly<Record<string, Problem>> = {
  NETWORK: 'NETWORK',
  SERVICE_UNAVAILABLE: 'SERVICE_UNAVAILABLE',
  RATE_LIMITED: 'SERVICE_UNAVAILABLE',
  UNAUTHENTICATED: 'SESSION',
  FORBIDDEN: 'FORBIDDEN',
  PAYLOAD_TOO_LARGE: 'FILE_TOO_LARGE',
  UNSUPPORTED_MEDIA_TYPE: 'TYPE_NOT_ALLOWED',
  // No known reason with it: say only what is certain.
  CONFLICT: 'CONFLICT',
};

/** The reason of a refused call, in the words of this control. */
export function problemOf(failure: ApiFailure): Problem {
  for (const { code } of failure.details) {
    const known = DETAIL_PROBLEMS[code];
    if (known) return known;
  }
  return CODE_PROBLEMS[failure.code] ?? 'OTHER';
}

/** The real type, read from the first bytes: the name and the browser's `type` can both be wrong. */
function sniff(head: Uint8Array): string | null {
  const starts = (...bytes: number[]) => bytes.every((byte, index) => head[index] === byte);
  if (starts(0x25, 0x50, 0x44, 0x46)) return 'application/pdf';
  if (starts(0xff, 0xd8, 0xff)) return 'image/jpeg';
  if (starts(0x89, 0x50, 0x4e, 0x47)) return 'image/png';
  return null;
}

/** No path, no control character, and no direction override (they disguise an extension). */
function isSafeName(name: string): boolean {
  const chars = [...name];
  if (chars.length < 1 || chars.length > MAX_NAME_CHARS || name.startsWith('.')) return false;
  return chars.every((char) => {
    const code = char.codePointAt(0) ?? 0;
    const control = code < 0x20 || (code >= 0x7f && code <= 0x9f);
    const override = (code >= 0x202a && code <= 0x202e) || (code >= 0x2066 && code <= 0x2069);
    return !control && !override && char !== '/' && char !== '\\';
  });
}

export type FileCheck = { ok: true; contentType: string } | { ok: false; problem: Problem };

export async function checkFile(file: File): Promise<FileCheck> {
  const refuse = (problem: Problem): FileCheck => ({ ok: false, problem });
  const name = file.name.trim();
  const dot = name.lastIndexOf('.');
  const named = dot < 0 ? undefined : EXTENSIONS[name.slice(dot + 1).toLowerCase()];
  if (!named) return refuse('TYPE_NOT_ALLOWED');
  if (file.size > MAX_FILE_BYTES) return refuse('FILE_TOO_LARGE');
  if (file.size < 1) return refuse('EMPTY_FILE');
  if (!isSafeName(name)) return refuse('INVALID_NAME');
  let head: Uint8Array;
  try {
    head = new Uint8Array(await file.slice(0, 8).arrayBuffer());
  } catch {
    return refuse('UNREADABLE');
  }
  const real = sniff(head);
  if (!real) return refuse('CONTENT_TYPE_MISMATCH');
  return real === named ? { ok: true, contentType: real } : refuse('EXTENSION_MISMATCH');
}
