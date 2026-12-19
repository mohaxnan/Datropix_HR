import type { EmployeeRef, HistoryEntry, RequestDetail, StepSpec } from '@/modules/approvals/approvalsTypes';

// How far the approval of a run is (T-0235): every step of the company's chain as it stands, never an assumed approver.

/** `later`: the request has not reached the step yet. */
export type StepState = 'approved' | 'waiting' | 'returned' | 'rejected' | 'skipped' | 'later';

export interface StepView {
  /** 1-based, as the server counts the steps. */
  step: number;
  state: StepState;
  /** Who decided it, or who it waits for; null when a role holds it or nobody is known. */
  person: EmployeeRef | null;
  /** The role it waits for (or moved to), when no person holds it. */
  roleCode: string | null;
  spec: StepSpec;
  /** When it was decided. */
  at: string | null;
}

export interface ApprovalProgress {
  approved: number;
  total: number;
  steps: StepView[];
}

const DECISIONS: ReadonlySet<HistoryEntry['event']> = new Set(['APPROVE', 'REJECT', 'RETURN', 'SKIP']);
const STATE_OF: Partial<Record<HistoryEntry['event'], StepState>> = { APPROVE: 'approved', REJECT: 'rejected', RETURN: 'returned', SKIP: 'skipped' };

/** The steps of the request's current round (a resubmitted request starts its steps again). */
export function approvalProgress({ request, steps, history }: Pick<RequestDetail, 'request' | 'steps' | 'history'>): ApprovalProgress {
  const round = history.filter((entry) => entry.round === request.round);
  const views = steps.map((spec, index): StepView => {
    const step = index + 1;
    const decided = round.findLast((entry) => entry.step === step && DECISIONS.has(entry.event));
    if (decided) {
      return { step, state: STATE_OF[decided.event]!, person: decided.actor, roleCode: null, spec, at: decided.occurred_at };
    }
    if (request.status === 'IN_APPROVAL' && request.current_step === step) {
      return { step, state: 'waiting', person: request.assignee, roleCode: request.assignee ? null : request.assignee_role_code, spec, at: null };
    }
    // Approved without a line of its own (an old request): the request says it was approved.
    if (request.status === 'APPROVED') return { step, state: 'approved', person: null, roleCode: null, spec, at: null };
    // Moved to a role or a person before anybody decided (escalated, handed over): who holds it now.
    const moved = round.findLast((entry) => entry.step === step && (entry.to || entry.to_role_code));
    return { step, state: 'later', person: moved?.to ?? null, roleCode: moved?.to_role_code ?? null, spec, at: null };
  });
  return { approved: views.filter(({ state }) => state === 'approved').length, total: views.length, steps: views };
}

/** Up to two letters of a name: the first letter of its first and of its last word. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return '';
  const first = [...words[0]!][0] ?? '';
  const last = words.length > 1 ? ([...words[words.length - 1]!][0] ?? '') : '';
  return `${first}${last}`.toUpperCase();
}
