import type { ApiFailure } from '@/lib/apiResult';
import type { RosterImportResult, RosterImportRow } from './scheduleTypes';

// The roster from one Excel file (T-0262 S2): the rules the screen needs to word the server's answers.

/** Limits of the server (`attendance::roster_import`): a larger file is refused here before it is sent. */
export const MAX_ROSTER_FILE = 2 * 1024 * 1024;
export const MAX_ROSTER_ROWS = 1000;
/** How far ahead a row may go (the server: today up to 366 days ahead). */
export const ROSTER_FILE_DAYS_AHEAD = 366;

/** Why the file is not taken as a whole (413 / 415 / 400 `file`, or not readable here); `columns` = the fields it is about. */
export interface RosterFileRefusal {
  code: string;
  columns: string[];
}

/** Codes of the file as a whole that have their own sentence; any other `file` code reads as "not an .xlsx". */
export const FILE_REFUSAL_CODES = [
  'NOT_XLSX',
  'MACROS_NOT_ALLOWED',
  'TOO_LARGE',
  'EMPTY_FILE',
  'TOO_MANY_ROWS',
  'MISSING_COLUMNS',
  'REPEATED_COLUMNS',
  'UNREADABLE',
] as const;

/** The `file` refusal inside a failure, or null when the failure is about something else (403, network, …). */
export function fileRefusalOf(failure: ApiFailure): RosterFileRefusal | null {
  const ofFile = failure.details.find((detail) => detail.field === 'file');
  if (ofFile) {
    const code = (FILE_REFUSAL_CODES as readonly string[]).includes(ofFile.code) ? ofFile.code : 'NOT_XLSX';
    return { code, columns: failure.details.filter((detail) => detail.field !== 'file').map((detail) => detail.field) };
  }
  // A proxy may answer 413 / 415 without the contract body.
  if (failure.code === 'PAYLOAD_TOO_LARGE') return { code: 'TOO_LARGE', columns: [] };
  if (failure.code === 'UNSUPPORTED_MEDIA_TYPE') return { code: 'NOT_XLSX', columns: [] };
  return null;
}

/** No answer, or an answer that does not say whether the drafts were written. */
export const isUnsure = (failure: ApiFailure) => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);

/** The refusal of a chosen file before it is sent, or null. */
export function localRefusal(size: number): RosterFileRefusal | null {
  return size > MAX_ROSTER_FILE ? { code: 'TOO_LARGE', columns: [] } : null;
}

export const rejectedRows = (result: RosterImportResult): RosterImportRow[] => result.rows.filter((row) => row.status === 'REJECTED');

/** The first and last day of the drafts the file wrote, or null when it wrote none. */
export function draftedRange(result: RosterImportResult): { from: string; to: string } | null {
  const dates = result.rows
    .filter((row) => row.status === 'DRAFTED' && row.date)
    .map((row) => row.date!)
    .sort();
  return dates.length > 0 ? { from: dates[0]!, to: dates[dates.length - 1]! } : null;
}

/** The i18n keys of one problem, most precise first (`rosterImport.problem.<field>.<code>`). */
export function problemKeys(problem: { field: string; code: string }): string[] {
  return [`rosterImport.problem.${problem.field}.${problem.code}`, `rosterImport.problem.${problem.field}.other`, 'rosterImport.problem.row.other'];
}
