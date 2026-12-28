import type { ApiFailure } from '@/lib/apiResult';
import type { RosterGroupBy } from './scheduleApi';
import type {
  RosterAffectedRequest,
  RosterConflict,
  RosterConflictCode,
  RosterDayCount,
  RosterGroup,
  RosterPublishInput,
  RosterPublishPreview,
  RosterRow,
  RosterScopeInput,
} from './scheduleTypes';

/**
 * Pure helpers of the roster tools (T-0262 S1, no React): the row groups and their sizes, the counters of each
 * day, the conflicts across days of the publish preview, and the audited exception that lets a planner publish
 * a roster with a legal conflict. The server judges; these only arrange what it sent.
 */

// --- groups and counters ---------------------------------------------------------------------------

/** One group of the loaded rows: its org unit / work location (null = none), its size over all pages, its rows. */
export interface RosterSection {
  id: string | null;
  employees: number;
  rows: RosterRow[];
}

/** The group key of a row under a grouping. */
export function groupIdOf(row: RosterRow, groupBy: RosterGroupBy): string | null {
  return groupBy === 'ORG_UNIT' ? row.org_unit_id : row.work_location_id;
}

/**
 * The loaded rows cut into their groups, in row order (the server orders by group, then code). A group's size is
 * the server's count over every page; a group the server did not list (should not happen) counts its loaded rows.
 * Without grouping: one section with every row.
 */
export function rosterSections(rows: readonly RosterRow[], groups: readonly RosterGroup[], groupBy: RosterGroupBy | ''): RosterSection[] {
  if (!groupBy) return [{ id: null, employees: rows.length, rows: [...rows] }];
  const sizes = new Map(groups.map((group) => [group.id ?? null, group.employees]));
  const sections: RosterSection[] = [];
  for (const row of rows) {
    const id = groupIdOf(row, groupBy);
    const last = sections.at(-1);
    if (last && last.id === id) last.rows.push(row);
    else sections.push({ id, employees: 0, rows: [row] });
  }
  return sections.map((section) => ({ ...section, employees: sizes.get(section.id) ?? section.rows.length }));
}

/** The counters by date (`day_counts` covers every employee of the filter, not only the loaded page). */
export function dayCountsByDate(counts: readonly RosterDayCount[]): ReadonlyMap<string, RosterDayCount> {
  return new Map(counts.map((count) => [count.date, count]));
}

export const DAY_COUNT_KEYS = ['planned', 'off', 'on_leave', 'unassigned'] as const;
export type DayCountKey = (typeof DAY_COUNT_KEYS)[number];

// --- conflicts across days -------------------------------------------------------------------------

export const CONFLICT_CODES: readonly RosterConflictCode[] = ['WEEKLY_HOURS_OVER_LEGAL', 'SHORT_DAILY_REST', 'OVERLAPPING_SHIFTS', 'SHIFT_ON_LEAVE'];

/** The preview's conflicts split into the ones that block publishing (legal) and the warnings, each by date then person. */
export function splitConflicts(conflicts: readonly RosterConflict[]): { blocking: RosterConflict[]; warnings: RosterConflict[] } {
  const ordered = [...conflicts].sort(
    (a, b) => a.date.localeCompare(b.date) || a.employee_id.localeCompare(b.employee_id) || CONFLICT_CODES.indexOf(a.code) - CONFLICT_CODES.indexOf(b.code),
  );
  return { blocking: ordered.filter((conflict) => conflict.blocking), warnings: ordered.filter((conflict) => !conflict.blocking) };
}

/** One legal conflict named by a refused publish (409 detail `{field: employee id, code: CODE_yyyymmdd}`). */
export interface RefusedConflict {
  employeeId: string;
  code: RosterConflictCode;
  date: string;
}

const REFUSED_RE = new RegExp(`^(${CONFLICT_CODES.join('|')})_(\\d{4})(\\d{2})(\\d{2})$`);

/** The legal conflicts a 409 publish refusal lists; empty when the refusal is about something else. */
export function refusedConflicts(failure: ApiFailure): RefusedConflict[] {
  if (failure.code !== 'CONFLICT') return [];
  return failure.details.flatMap((detail) => {
    const match = REFUSED_RE.exec(detail.code);
    if (!match) return [];
    return [{ employeeId: detail.field, code: match[1] as RosterConflictCode, date: `${match[2]}-${match[3]}-${match[4]}` }];
  });
}

// --- requests on a removed or replaced shift (T-0262 S3) ------------------------------------------------

/** The requests a publish closes (they wait) and the ones it leaves (approved), each by day then person. */
export function splitAffected(requests: readonly RosterAffectedRequest[] | undefined): { closing: RosterAffectedRequest[]; approved: RosterAffectedRequest[] } {
  const ordered = [...(requests ?? [])].sort((a, b) => a.work_date.localeCompare(b.work_date) || a.employee_id.localeCompare(b.employee_id));
  return { closing: ordered.filter((request) => request.status === 'PENDING'), approved: ordered.filter((request) => request.status === 'APPROVED') };
}

/**
 * What a publish or an unpublish did to requests, as counts. `closed_requests` counts every closed one, also those of
 * employees whose attendance the reader may not see (they are not in the list).
 */
export function requestsOutcome(result: { closed_requests?: number; affected_requests?: RosterAffectedRequest[] }): { closed: number; approvedLeft: number } {
  return { closed: result.closed_requests ?? 0, approvedLeft: splitAffected(result.affected_requests).approved.length };
}

// --- the audited exception ---------------------------------------------------------------------------

/** `legal_exception_reason`: 1–300 characters (the server counts characters, not bytes). */
export const LEGAL_EXCEPTION_REASON_MAX = 300;

export type ExceptionReasonProblem = 'REQUIRED' | 'TOO_LONG';

export function exceptionReasonProblem(reason: string): ExceptionReasonProblem | null {
  const trimmed = reason.trim();
  if (!trimmed) return 'REQUIRED';
  return [...trimmed].length > LEGAL_EXCEPTION_REASON_MAX ? 'TOO_LONG' : null;
}

/** The server's refusal of the reason (400 detail on `legal_exception_reason`), or null. */
export function exceptionRefusal(failure: ApiFailure): string | null {
  return failure.details.find((detail) => detail.field === 'legal_exception_reason')?.code ?? null;
}

export interface PublishChoice {
  notify: boolean;
  /** The planner ticked «the company holds an approved exception». */
  accept: boolean;
  reason: string;
}

/**
 * May the planner press «نشر»: there is something to publish, and a legal conflict is covered by the exception
 * with a valid reason. Warnings never stop it.
 */
export function mayPublish(preview: RosterPublishPreview | null, choice: PublishChoice): boolean {
  if (!preview || preview.changes.length === 0) return false;
  if (!preview.blocked) return true;
  return choice.accept && exceptionReasonProblem(choice.reason) === null;
}

/**
 * The publish body. The exception is sent only while the preview is blocked and the switch is on: the server
 * refuses a reason without the switch (ONLY_WITH_ACCEPT) and keeps the reason only when it covered a legal conflict.
 */
export function publishInput(scope: RosterScopeInput, preview: RosterPublishPreview | null, choice: PublishChoice): RosterPublishInput {
  const body: RosterPublishInput = { ...scope, notify: choice.notify };
  if (preview?.blocked && choice.accept) {
    body.accept_legal_conflicts = true;
    body.legal_exception_reason = choice.reason.trim();
  }
  return body;
}
