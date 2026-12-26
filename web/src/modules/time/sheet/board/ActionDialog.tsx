import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sheetApi } from '../sheetApi';
import type { SheetBoardAction, SheetBoardActionResult, SheetBoardIssue, SheetKey } from '../sheetTypes';
import { useSheetText } from '../sheetUi';
import { useSheetTranslation } from '../useSheetTranslation';
import { REASON_MAX, issueKey, minutesOfDay, reasonProblem, toActionInput, waivedDays } from './boardModel';
import { useActionLabel } from './BoardParts';

/** At most this many days are listed in the warning of a waiver; the rest are counted. */
const DAYS_LISTED = 8;

/**
 * One action on the issues that allow it: the reason (WAIVE: required, APPLY: optional, UNDO: none), what the
 * action does, and for a waiver every minute it covers on each day (q687-4). The answer, refusals included,
 * goes back to the page (q687-7); only a refusal of the whole call stays here.
 */
export function ActionDialog({
  sheetKey,
  action,
  sent,
  notApplicable,
  later,
  onClose,
  onDone,
  onConfirmed,
}: {
  sheetKey: SheetKey;
  action: SheetBoardAction;
  /** The issues that allow the action (at most 200). */
  sent: readonly SheetBoardIssue[];
  /** Chosen issues the action does not apply to: they stay as they are. */
  notApplicable: number;
  /** Issues that allow it beyond the 200 of one call: they stay chosen for the next batch. */
  later: number;
  onClose: () => void;
  onDone: (result: SheetBoardActionResult) => void;
  /** The sheet was confirmed meanwhile (409 SHEET_CONFIRMED). */
  onConfirmed: () => void;
}) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const text = useSheetText();
  const label = useActionLabel();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const one = sent.length === 1 ? sent[0]! : null;
  const name = label(action, one);
  const waived = action === 'WAIVE' ? waivedDays(sent) : [];
  const days = new Set(sent.map((issue) => issue.work_date)).size;
  const people = new Set(sent.map((issue) => issue.employee.id)).size;

  const problemText = (problem: 'REQUIRED' | 'LENGTH' | null) =>
    problem === 'REQUIRED' ? t('board.dialog.reasonRequired') : problem === 'LENGTH' ? t('board.dialog.reasonLength') : null;

  async function submit(): Promise<boolean> {
    const problem = problemText(reasonProblem(action, reason));
    setError(problem);
    setFailure(null);
    if (problem) return true;
    setSaving(true);
    const outcome = await callApi(() => sheetApi.boardAct(client, sheetKey, toActionInput(action, sent, reason)));
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const detail = outcome.failure.details[0];
    if (detail?.code === 'SHEET_CONFIRMED') {
      onConfirmed();
      return false;
    }
    if (detail?.field === 'reason') {
      setError(problemText(detail.code === 'REQUIRED' ? 'REQUIRED' : 'LENGTH'));
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={one ? t('act.for', { action: name, subject: text.subject(one) }) : t('board.dialog.title', { action: name, n: sent.length })}
      description={t(`board.dialog.${action}`)}
      saving={saving}
      failure={failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={name}
    >
      {one ? null : <p className="text-sm">{t('board.dialog.summary', { days, people })}</p>}
      {notApplicable > 0 ? <p className="text-sm text-muted-foreground">{t('board.bulk.notApplicable', { action: name, n: notApplicable })}</p> : null}
      {later > 0 ? <p className="text-sm text-muted-foreground">{t('board.bulk.later', { n: later })}</p> : null}
      {waived.length > 0 ? (
        <InlineMessage tone="warning">
          <p>{t('board.dialog.wholeDay')}</p>
          <ul className="mt-1 list-disc ps-5">
            {waived.slice(0, DAYS_LISTED).map((issue) => (
              <li key={issueKey(issue)}>
                <bdi>{text.subject(issue)}</bdi>
                {': '}
                {minutesOfDay(issue)
                  .map((part) => `${t(`board.kind.${part.kind}`)} ${text.duration(part.minutes)}`)
                  .join(' · ')}
              </li>
            ))}
          </ul>
          {waived.length > DAYS_LISTED ? <p className="mt-1">{t('board.dialog.more', { n: waived.length - DAYS_LISTED })}</p> : null}
        </InlineMessage>
      ) : null}
      {action === 'UNDO' ? null : (
        <Field
          label={t('reason.label')}
          required={action === 'WAIVE'}
          hint={action === 'WAIVE' ? t('reason.hint') : t('board.dialog.reasonOptional')}
          error={error ?? undefined}
        >
          {(control) => (
            <Input
              {...control}
              name="reason"
              autoComplete="off"
              maxLength={REASON_MAX}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
                if (error) setError(null);
              }}
            />
          )}
        </Field>
      )}
    </FormDialog>
  );
}
