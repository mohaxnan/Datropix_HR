// Files that are sent before their record exists (T-0208): a request that is still being written. The server keeps
// them for 24 hours under an id this screen chose, for their sender only; the request takes them over when it is sent.
// Without React and without the control, so a form may check its files before the control's chunk is there.
import type { AttachmentState } from './attachmentQueue';

/** The `owner_type` of these files. */
export const UNSENT_OWNER_TYPE = 'unsent';

export interface HeldFile {
  /** The server's id; null before it knows the file. Never shown. */
  readonly id: string | null;
  readonly name: string;
  readonly state: AttachmentState;
}

/** What a form remembers of one file field: the id the files are kept under, and the files. */
export interface UnsentFiles {
  readonly owner: string;
  readonly files: readonly HeldFile[];
}

/** A random id (UUID v4). `crypto.randomUUID` is missing on a page that is not served over https. */
function randomId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6]! & 0x0f) | 0x40;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}

export const noUnsentFiles = (): UnsentFiles => ({ owner: randomId(), files: [] });

/** Those the server has: they can go with the request, also while they are still being checked. */
export const unsentIds = (files: readonly HeldFile[]): string[] =>
  files.flatMap((file) => (file.id !== null && (file.state === 'checking' || file.state === 'ready') ? [file.id] : []));

/** Why the files cannot go with the request now; null = they can, or there are none. */
export function unsentProblem(files: readonly HeldFile[]): 'uploading' | 'not_uploaded' | 'unusable' | null {
  const any = (...states: AttachmentState[]) => files.some((file) => states.includes(file.state));
  if (any('preparing', 'waiting', 'uploading')) return 'uploading';
  if (any('not_uploaded', 'incomplete')) return 'not_uploaded';
  // `refused` was never attached: it only explains itself in the list.
  return any('harmful', 'check_failed') ? 'unusable' : null;
}
