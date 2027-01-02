import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';

/**
 * Who approves the runs of a pay group and who works on them (T-0250 S3, `/v1/payroll/pay-groups/{id}/people`), as the
 * page edits it. Pure: no React, no client. The approvers and the managers are saved apart, against one `version`.
 */

export type Team = Schemas['PayGroupPeople'];
export type GroupRole = Schemas['GroupRole'];
type EmployeeRef = Schemas['EmployeeRef'];

/** The server takes this many (`approver_membership_ids` TOO_MANY, `managers` TOO_MANY). */
export const MAX_APPROVERS = 20;
export const MAX_MANAGERS = 100;

export interface Person {
  /** '' = nobody chosen yet. */
  id: string;
  /** null for a user without an employee record. */
  employee: EmployeeRef | null;
  /** false: he left or lost his access. */
  active: boolean;
  /** false: he may not open approval requests, so he is no approver. */
  canDecide: boolean;
}

export interface TeamRow extends Person {
  /** Stays with the row while its person changes. */
  key: string;
}
export interface ManagerRow extends TeamRow {
  /** '' = no role chosen yet. */
  role: GroupRole | '';
}
export interface ApprovalDraft {
  on: boolean;
  rows: readonly TeamRow[];
}
export type ManagersDraft = readonly ManagerRow[];

export const approvalOf = (team: Team): ApprovalDraft => ({
  on: team.approval_required,
  rows: [...team.approvers].sort((a, b) => a.position - b.position).map(({ membership_id: id, employee, active, can_decide: decides }) => ({ key: id, id, employee, active, canDecide: decides !== false })),
});

export const managersOf = (team: Team): ManagersDraft =>
  team.managers.map(({ membership_id: id, employee, active, role }) => ({ key: id, id, employee, active, canDecide: true, role }));

/** Who reviews the attendance sheets of the group; null = nobody is named. */
export const reviewerOf = ({ attendance_reviewer: one }: Team): Person | null =>
  one ? { id: one.membership_id, employee: one.employee, active: one.active, canDecide: true } : null;
export const sameReviewer = (a: Person | null, b: Person | null): boolean => (a?.id ?? '') === (b?.id ?? '');

const sameOrder = (a: readonly TeamRow[], b: readonly TeamRow[]) => a.length === b.length && a.every(({ id }, index) => id === b[index]!.id);

/** The order counts: they decide one after the other. */
export const sameApproval = (a: ApprovalDraft, b: ApprovalDraft): boolean => a.on === b.on && sameOrder(a.rows, b.rows);

/** The order counts: the server keeps the one that was saved. */
export const sameManagers = (a: ManagersDraft, b: ManagersDraft): boolean => sameOrder(a, b) && a.every(({ role }, index) => role === b[index]!.role);

/** The row at `from` stands at `to` afterwards; everything else keeps its order. */
export function moved<T>(rows: readonly T[], from: number, to: number): T[] {
  const next = [...rows];
  const [row] = next.splice(from, 1);
  next.splice(to, 0, row!);
  return next;
}

/** What is wrong with a row, by its key: `payroll:team.err.<value>`. */
export type RowProblems = ReadonlyMap<string, 'person' | 'role' | 'gone' | 'twice' | 'cannotDecide'>;

/**
 * What the server would refuse. `gone` = without access now, `cannotDecide` = without the right to open requests: he must be taken out before the switch is turned on or the
 * list changes; turning the switch off alone keeps him.
 */
export function approvalProblems(draft: ApprovalDraft, saved: ApprovalDraft): { empty: boolean; rows: RowProblems } {
  const judged = draft.on || !sameOrder(draft.rows, saved.rows);
  const rows = new Map<string, 'person' | 'gone' | 'cannotDecide'>();
  for (const { key, id, active, canDecide } of draft.rows) {
    if (!id) rows.set(key, 'person');
    else if (judged && !active) rows.set(key, 'gone');
    else if (judged && !canDecide) rows.set(key, 'cannotDecide');
  }
  return { empty: draft.on && draft.rows.length === 0, rows };
}

/** A manager without access may stay as he was; a new one, or one with a new role, may not. */
export function managerProblems(draft: ManagersDraft, saved: ManagersDraft): RowProblems {
  const rows = new Map<string, 'person' | 'role' | 'gone'>();
  for (const row of draft) {
    if (!row.id) rows.set(row.key, 'person');
    else if (!row.role) rows.set(row.key, 'role');
    else if (!row.active && !saved.some(({ id, role }) => id === row.id && role === row.role)) rows.set(row.key, 'gone');
  }
  return rows;
}

const REFUSED: Record<string, 'gone' | 'twice' | 'cannotDecide' | undefined> = { NOT_FOUND: 'gone', DUPLICATE: 'twice', CANNOT_DECIDE: 'cannotDecide' };

/** The rows a refusal names (`approver_membership_ids[2]` NOT_FOUND), by their key. */
export function refusedRows(failure: ApiFailure | null, field: 'approver_membership_ids' | 'managers', rows: readonly TeamRow[]): RowProblems {
  const found = new Map<string, 'gone' | 'twice' | 'cannotDecide'>();
  for (const { field: at, code } of failure?.details ?? []) {
    const row = at.startsWith(`${field}[`) ? rows[Number.parseInt(at.slice(field.length + 1), 10)] : undefined;
    const problem = REFUSED[code];
    if (row && problem) found.set(row.key, problem);
  }
  return found;
}

/** 409 `expected_version`: the approvers or the managers were changed after they were read. */
export const isStale = (failure: ApiFailure): boolean => failure.code === 'CONFLICT' && failure.details.some(({ field }) => field === 'expected_version');

/** No answer, or one that does not tell: the change may have been saved. */
export const isUnknown = (failure: ApiFailure): boolean => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);
