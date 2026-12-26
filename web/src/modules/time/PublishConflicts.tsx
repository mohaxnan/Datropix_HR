import { OctagonAlertIcon, TriangleAlertIcon } from 'lucide-react';
import { Field, InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { type RefusedConflict, LEGAL_EXCEPTION_REASON_MAX, exceptionReasonProblem, splitConflicts } from './rosterToolsModel';
import type { RosterConflict } from './scheduleTypes';
import { textareaClasses, useHours } from './scheduleUi';
import { useScheduleTranslation } from './useScheduleTranslation';

/**
 * The conflicts across days in «مراجعة ونشر الجدول» (T-0262 S1). Legal ones (Labor Law Art. 98) block the publish
 * unless the company records an approved exception with a reason (audited); the others only warn. A blocking line
 * says «يمنع النشر» in words and has its own icon and tone, never colour alone.
 */

/** "45 دقيقة" under an hour, else hours ("52 ساعة", "9.5 ساعة"). */
function useDuration() {
  const { t } = useScheduleTranslation();
  const hours = useHours();
  return (minutes: number) => (minutes < 60 ? t('common.minutes', { n: minutes }) : hours(minutes));
}

/** The reason of one conflict, with its measured minutes, limit and article when the server sent them. */
function useConflictReason() {
  const { t } = useScheduleTranslation();
  const duration = useDuration();
  return (conflict: Pick<RosterConflict, 'code' | 'minutes' | 'limit_minutes' | 'law_article'>) => {
    const needsLimit = conflict.code === 'WEEKLY_HOURS_OVER_LEGAL' || conflict.code === 'SHORT_DAILY_REST';
    const measured = conflict.minutes !== null && (!needsLimit || conflict.limit_minutes !== null);
    const reason = measured
      ? t(`publish.conflict.${conflict.code}`, { minutes: duration(conflict.minutes ?? 0), limit: duration(conflict.limit_minutes ?? 0) })
      : t(`publish.conflict.${conflict.code}_plain`);
    return conflict.law_article !== null ? t('publish.conflict.article', { reason, article: conflict.law_article }) : reason;
  };
}

function ConflictLine({ conflict, employeeName }: { conflict: RosterConflict; employeeName: (id: string) => string }) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  const reason = useConflictReason();
  const values = { name: employeeName(conflict.employee_id), date: dates.civil(conflict.date), reason: reason(conflict) };
  return (
    <li>
      <span className="font-medium">{conflict.blocking ? t('publish.conflict.blocks') : t('publish.conflict.warns')}</span>
      {' — '}
      {conflict.code === 'WEEKLY_HOURS_OVER_LEGAL' ? t('publish.conflict.weekLine', values) : t('publish.conflict.line', values)}
    </li>
  );
}

/** The blocking conflicts (danger box) and the warnings (warning box) of a publish preview. */
export function ConflictLists({ conflicts, employeeName }: { conflicts: readonly RosterConflict[]; employeeName: (id: string) => string }) {
  const { t } = useScheduleTranslation();
  const { blocking, warnings } = splitConflicts(conflicts);
  return (
    <>
      {blocking.length > 0 ? (
        <InlineMessage tone="danger">
          <p className="flex items-center gap-2 font-semibold">
            <OctagonAlertIcon className="size-4 shrink-0" aria-hidden="true" />
            {t('publish.blocking', { count: blocking.length })}
          </p>
          <ul aria-label={t('publish.blocking', { count: blocking.length })} className="mt-1 list-disc ps-5">
            {blocking.map((conflict, index) => (
              <ConflictLine key={`${conflict.employee_id}-${conflict.date}-${conflict.code}-${index}`} conflict={conflict} employeeName={employeeName} />
            ))}
          </ul>
          <p className="mt-1 text-xs">{t('publish.blockingNote')}</p>
        </InlineMessage>
      ) : null}
      {warnings.length > 0 ? (
        <InlineMessage tone="warning">
          <p className="flex items-center gap-2 font-medium">
            <TriangleAlertIcon className="size-4 shrink-0" aria-hidden="true" />
            {t('publish.conflictWarnings', { count: warnings.length })}
          </p>
          <ul aria-label={t('publish.conflictWarnings', { count: warnings.length })} className="mt-1 list-disc ps-5">
            {warnings.map((conflict, index) => (
              <ConflictLine key={`${conflict.employee_id}-${conflict.date}-${conflict.code}-${index}`} conflict={conflict} employeeName={employeeName} />
            ))}
          </ul>
          <p className="mt-1 text-xs">{t('publish.warningsNote')}</p>
        </InlineMessage>
      ) : null}
    </>
  );
}

/**
 * The approved-exception switch and its reason (1–300 characters, audited). `serverProblem` is the server's
 * refusal of the reason; the field shows its own problem only after the switch is on.
 */
export function LegalExceptionFields({
  accept,
  reason,
  serverProblem,
  disabled,
  onAccept,
  onReason,
}: {
  accept: boolean;
  reason: string;
  serverProblem: string | null;
  disabled: boolean;
  onAccept: (accept: boolean) => void;
  onReason: (reason: string) => void;
}) {
  const { t } = useScheduleTranslation();
  const problem = serverProblem ?? (accept && reason.length > 0 ? exceptionReasonProblem(reason) : null);
  const length = [...reason.trim()].length;
  return (
    <fieldset className="flex flex-col gap-2 rounded-input border border-danger-border px-3 py-2">
      <legend className="px-1 text-sm font-medium">{t('publish.exception.legend')}</legend>
      <div className="flex flex-col">
        <CheckboxField name="accept_legal_conflicts" label={t('publish.exception.accept')} checked={accept} disabled={disabled} onChange={onAccept} />
        <p className="text-xs text-muted-foreground">{t('publish.exception.acceptHint')}</p>
      </div>
      {accept ? (
        <Field
          label={t('publish.exception.reason')}
          required
          hint={`${t('publish.exception.reasonHint')} ${t('publish.exception.count', { n: length })}`}
          error={problem ? t(`publish.exception.${problem}`, { defaultValue: t('publish.exception.REQUIRED') }) : undefined}
        >
          {(control) => (
            <textarea
              {...control}
              name="legal_exception_reason"
              rows={2}
              maxLength={LEGAL_EXCEPTION_REASON_MAX}
              disabled={disabled}
              className={textareaClasses}
              value={reason}
              onChange={(event) => onReason(event.target.value)}
            />
          )}
        </Field>
      ) : null}
    </fieldset>
  );
}

/** A publish refused with 409 because a legal conflict appeared after the review: who, which day, which rule. */
export function RefusedConflictsMessage({ refused, employeeName }: { refused: readonly RefusedConflict[]; employeeName: (id: string) => string }) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  return (
    <InlineMessage tone="danger" role="alert">
      <p className="font-medium">{t('publish.refused.title')}</p>
      <ul className="mt-1 list-disc ps-5">
        {refused.map((item, index) => (
          <li key={`${item.employeeId}-${item.date}-${item.code}-${index}`}>
            {t('publish.refused.line', { name: employeeName(item.employeeId), date: dates.civil(item.date), reason: t(`publish.conflict.${item.code}_plain`) })}
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}
