import { useDateFormatters } from '@/lib/date';
import type { HistoryEntry, RequestDetail } from './approvalsTypes';
import { useMemberLabel, useRoleName, useRoleNamesFor } from './approvalsUi';
import { roleOfStep } from './historyPeople';
import { useApprovalsTranslation } from './useApprovalsTranslation';

// What happened on a request, in words (T-0236 slice 6 A3): the same sentence on its step and in the history.

/** In what capacity the line was written; an answer without it (an older server) tells only the system apart. */
export const actedAs = (entry: HistoryEntry): NonNullable<HistoryEntry['acted_as']> => entry.acted_as ?? (entry.actor_membership_id ? 'SELF' : 'SYSTEM');

/** Why a step has no approver of its own (`HistoryEntry.reason`): one sentence each for «passed over» and «handed on». */
const NO_APPROVER_REASONS = ['no_actor', 'no_department_head', 'self_actor', 'chosen_person_left'] as const;
/** The path left the step to the system, which may not approve it now: a person decides. */
const AUTO_HELD = 'auto_held';

/** The text key of what happened. */
export function eventKey(entry: HistoryEntry): string {
  const { event, reason } = entry;
  const capacity = actedAs(entry);
  if (capacity === 'IN_PLACE') {
    if (event === 'DELEGATE') return 'history.handedOver';
    if (event === 'APPROVE' || event === 'REJECT' || event === 'RETURN') return `history.inPlace.${event}`;
  }
  if (capacity === 'SYSTEM') {
    if (event === 'APPROVE' || event === 'REJECT' || event === 'DELEGATE') return `history.bySystem.${event}`;
    if (event === 'ESCALATE' && reason === AUTO_HELD) return 'history.bySystem.HELD';
  }
  const known = NO_APPROVER_REASONS.find((one) => one === reason);
  return known && (event === 'SKIP' || event === 'ESCALATE') ? `history.noApprover.${event}.${known}` : `history.${event}`;
}

/** What belongs to the request as a whole, not to the approval of a step. */
const OF_THE_REQUEST: ReadonlySet<HistoryEntry['event']> = new Set(['SUBMIT', 'RESUBMIT', 'CANCEL']);

/** The lines of a step in the present round, oldest first; of its reminders only the last (the history has them all). */
export function linesOfStep({ request, history }: Pick<RequestDetail, 'request' | 'history'>, step: number): HistoryEntry[] {
  const lines = history.filter((entry) => entry.round === request.round && entry.step === step && !OF_THE_REQUEST.has(entry.event));
  const last = lines.findLast((entry) => entry.event === 'REMIND');
  return lines.filter((entry) => entry.event !== 'REMIND' || entry === last);
}

/** "Approved — by X (on behalf of Y) · to Z". */
export function useHistoryLine(detail: RequestDetail) {
  const { t } = useApprovalsTranslation();
  const member = useMemberLabel();
  const { history, request } = detail;
  const roleName = useRoleName(useRoleNamesFor(history.flatMap((entry) => [entry.to_role_code, roleOfStep(detail, entry)])));
  // Who acted, when the server has no name for him (an account without an employee record): never his id (T-0189).
  const unnamed = (entry: HistoryEntry): string => {
    if (entry.actor_membership_id === request.requester_membership_id) return t('history.unnamed.requester');
    if (entry.event !== 'APPROVE' && entry.event !== 'REJECT' && entry.event !== 'RETURN') return t('history.unnamed.user');
    if (actedAs(entry) === 'IN_PLACE') return t('history.unnamed.user');
    const role = roleOfStep(detail, entry);
    return role ? t('history.unnamed.approverRole', { role: roleName(role) }) : t('history.unnamed.approver');
  };
  return (entry: HistoryEntry) => (
    <>
      <span className="font-medium">{t(eventKey(entry))}</span>
      {' — '}
      {t('history.by', { actor: member(entry.actor_membership_id, entry.actor, unnamed(entry)) })}
      {entry.on_behalf_of_membership_id ? (
        <> ({t(actedAs(entry) === 'IN_PLACE' || actedAs(entry) === 'SYSTEM' ? 'history.insteadOf' : 'history.onBehalf', { actor: member(entry.on_behalf_of_membership_id, entry.on_behalf_of, t('history.unnamed.approver')) })})</>
      ) : null}
      {entry.to_membership_id || entry.to_role_code ? (
        <> · {t('history.to', { actor: entry.to_membership_id ? member(entry.to_membership_id, entry.to, t('history.unnamed.approver')) : roleName(entry.to_role_code) })}</>
      ) : null}
    </>
  );
}

/** Under a step of the path: what happened on it, by whom and when; why, where somebody acted in the approver's place. */
export function StepRecord({ lines, line }: { lines: readonly HistoryEntry[]; line: ReturnType<typeof useHistoryLine> }) {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  if (lines.length === 0) return null;
  return (
    <div className="flex flex-col gap-1 text-xs">
      {lines.map((entry) => (
        <div key={entry.id} className="break-words">
          <p>
            {line(entry)} · <time dateTime={entry.occurred_at}>{dates.instant(entry.occurred_at)}</time>
          </p>
          {actedAs(entry) === 'IN_PLACE' && entry.comment ? <p className="text-muted-foreground">{t('history.why', { reason: entry.comment })}</p> : null}
        </div>
      ))}
    </div>
  );
}
