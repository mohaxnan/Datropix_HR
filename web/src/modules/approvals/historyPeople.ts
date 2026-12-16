import type { HistoryEntry, RequestDetail } from './approvalsTypes';

/**
 * The role that held the step when `entry` was written, or null when a person held it or it is not certain:
 * where the step was moved last, else the step's own role. The answer carries the steps of the current round
 * only, so an earlier round is never given a role from them.
 */
export function roleOfStep({ request, steps, history }: Pick<RequestDetail, 'request' | 'steps' | 'history'>, entry: HistoryEntry): string | null {
  if (!entry.step) return null;
  const before = history.slice(0, history.findIndex((candidate) => candidate.id === entry.id));
  const moved = before.findLast((item) => item.round === entry.round && item.step === entry.step && (item.to_role_code || item.to_membership_id));
  if (moved) return moved.to_role_code;
  const step = entry.round === request.round ? steps[entry.step - 1] : undefined;
  return step?.actor === 'ROLE' ? (step.role_code ?? null) : null;
}
