import { PencilIcon } from 'lucide-react';
import { Fragment, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, TableRegion, useMemberLabel } from '@/modules/approvals/approvalsUi';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { leaveApi } from './leaveApi';
import { type Errors, dayWords, formatDaysX100 } from './leaveModel';
import type { EmployeeBalanceYear, LeaveYearEndCorrectionInput, LeaveYearEndLine, LeaveYearEndRule } from './leaveTypes';
import { Days, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';
import {
  type CorrectionValues,
  YEAR_END_REASON,
  correctionFieldErrors,
  correctionRefusal,
  hasLaterLine,
  isCorrectable,
  lapsedOf,
  standingOf,
  validateCorrection,
  wasWritten,
} from './yearEndCorrectionModel';

type Translate = ReturnType<typeof useLeaveTranslation>['t'];

/** "Carry up to 30 days" / "Carry up to the cap" / "Carry the whole balance" / "Reset the balance". */
export function yearEndRuleWords(t: Translate, rule: LeaveYearEndRule, capDays: number | null): string {
  return rule === 'CARRY_UP_TO' && capDays !== null
    ? t('year.rule.CARRY_UP_TO', { days: t('common.days', { n: capDays, count: capDays }) })
    : t(`year.rule.${rule === 'CARRY_UP_TO' ? 'CARRY_UP_TO_CAP' : rule}`);
}

const daysText = (t: Translate, x100: number): string => t('common.days', { ...dayWords(formatDaysX100(x100)) });
const lapsedText = (t: Translate, x100: number): string => (x100 === 0 ? t('year.noneLapsed') : daysText(t, x100));

/**
 * The written year ends, newest first: what was held, and what is carried and lapses now. A corrected one also says
 * what the daily job had written, and lists its corrections under it. HR corrects from the row ({@link CorrectDialog}).
 */
export function YearEndLines({
  employee,
  lines,
  mayCorrect,
  onCorrected,
}: {
  employee: EntitlementEmployee;
  lines: readonly LeaveYearEndLine[];
  mayCorrect: boolean;
  onCorrected: (saved: EmployeeBalanceYear, text: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const leaveTypes = useLeaveTypes();
  const [correcting, setCorrecting] = useState<LeaveYearEndLine | null>(null);
  if (lines.length === 0) return <p className="text-sm text-muted-foreground">{t('year.noLines')}</p>;
  const columns = mayCorrect ? 8 : 7;
  return (
    <>
      <TableRegion label={t('year.lines')}>
        <table className="stack-table w-full text-sm">
          <caption className="sr-only">{t('year.lines')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={leaveThClasses}>{t('year.col.end')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.type')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.held')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.kept')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.lapsed')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.rule')}</th>
              <th scope="col" className={leaveThClasses}>{t('year.col.written')}</th>
              {mayCorrect ? <th scope="col" className={leaveThClasses}>{t('yearFix.action')}</th> : null}
            </tr>
          </thead>
          <tbody>
            {lines.map((line) => {
              const standing = standingOf(line);
              const before = (x100: number, now: number) =>
                x100 === now ? null : <span className="block text-xs text-muted-foreground">{t('yearFix.wasWritten', { days: lapsedText(t, x100) })}</span>;
              const typeName = leaveTypes.name(line.leave_type_code);
              return (
                <Fragment key={`${line.leave_type_code}|${line.year_end}`}>
                  <tr className="border-t border-border">
                    <th scope="row" className={`${leaveThClasses} align-top`}>
                      {dates.civil(line.year_end)}
                    </th>
                    <td data-label={t('year.col.type')} className={leaveTdClasses}>{typeName}</td>
                    <td data-label={t('year.col.held')} className={leaveTdClasses}>
                      <Days x100={line.held_x100} />
                    </td>
                    <td data-label={t('year.col.kept')} className={leaveTdClasses}>
                      <Days x100={standing.kept_x100} />
                      {before(line.kept_x100, standing.kept_x100)}
                    </td>
                    <td data-label={t('year.col.lapsed')} className={leaveTdClasses}>
                      {lapsedText(t, standing.lapsed_x100)}
                      {before(line.lapsed_x100, standing.lapsed_x100)}
                    </td>
                    <td data-label={t('year.col.rule')} className={leaveTdClasses}>{yearEndRuleWords(t, line.rule, line.cap_days)}</td>
                    <td data-label={t('year.col.written')} className={leaveTdClasses}>{dates.instant(line.written_at)}</td>
                    {mayCorrect ? (
                      <td data-label={t('yearFix.action')} className={leaveTdClasses}>
                        {isCorrectable(line) ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            aria-label={t('yearFix.openFor', { type: typeName, date: dates.civil(line.year_end) })}
                            onClick={() => setCorrecting(line)}
                          >
                            <PencilIcon aria-hidden="true" />
                            {t('yearFix.open')}
                          </Button>
                        ) : (
                          <span className="text-muted-foreground">{t('yearFix.nothingHeld')}</span>
                        )}
                      </td>
                    ) : null}
                  </tr>
                  {line.corrections.length > 0 || line.pending_request_before ? (
                    <tr>
                      <td colSpan={columns} className="px-4 pb-3">
                        {line.pending_request_before ? <p className="text-xs text-muted-foreground">{t('yearFix.pendingBefore')}</p> : null}
                        {line.corrections.length > 0 ? <Corrections line={line} /> : null}
                      </td>
                    </tr>
                  ) : null}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </TableRegion>
      {correcting ? (
        <CorrectDialog
          employee={employee}
          line={correcting}
          typeName={leaveTypes.name(correcting.leave_type_code)}
          later={hasLaterLine(lines, correcting)}
          onClose={() => setCorrecting(null)}
          onSaved={(saved, text) => {
            setCorrecting(null);
            onCorrected(saved, text);
          }}
        />
      ) : null}
    </>
  );
}

/** Every correction of one year end, newest first: the first one is what the balance reads. */
function Corrections({ line }: { line: LeaveYearEndLine }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  return (
    <ul aria-label={t('yearFix.list')} className="mt-1 flex max-w-prose flex-col gap-1 border-s-2 border-border ps-3 text-xs text-muted-foreground">
      {line.corrections.map((one, index) => {
        const words = { lapsed: lapsedText(t, one.lapsed_x100), kept: daysText(t, one.kept_x100), when: dates.instant(one.corrected_at) };
        return (
          <li key={`${one.corrected_at}|${index}`} className="wrap-anywhere">
            {one.corrected_by_membership_id === null ? (
              t('yearFix.automatic', words)
            ) : (
              <>
                {t('yearFix.byPerson', { ...words, who: member(one.corrected_by_membership_id, null, t('takeBack.hr')) })}{' '}
                {t('takeBack.recordReason', { reason: one.reason })}
              </>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** HR says how many of the held days lapse; what is carried follows. */
function CorrectDialog({
  employee,
  line,
  typeName,
  later,
  onClose,
  onSaved,
}: {
  employee: EntitlementEmployee;
  line: LeaveYearEndLine;
  typeName: string;
  later: boolean;
  onClose: () => void;
  onSaved: (saved: EmployeeBalanceYear, text: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const standing = standingOf(line);
  const held = daysText(t, line.held_x100);
  const [values, setValues] = useState<CorrectionValues>({ lapsed: formatDaysX100(standing.lapsed_x100), reason: '' });
  const [errors, setErrors] = useState<Errors<keyof CorrectionValues>>({});
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** What was sent without a clear answer: looked for before anything is sent again. */
  const [unsure, setUnsure] = useState<LeaveYearEndCorrectionInput | null>(null);
  const [saving, setSaving] = useState(false);

  const lapsed = lapsedOf(line, values);
  const words = { min: YEAR_END_REASON.min, max: YEAR_END_REASON.max, held };
  const say = (key: string | undefined) => (key ? t(key, words) : undefined);

  function change(part: Partial<CorrectionValues>) {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => ({ ...prev, ...Object.fromEntries(Object.keys(part).map((field) => [field, undefined])) }));
    setRefusal(null);
  }

  function done(saved: EmployeeBalanceYear, sent: LeaveYearEndCorrectionInput) {
    onSaved(
      saved,
      t('yearFix.saved', {
        date: dates.civil(line.year_end),
        kept: daysText(t, line.held_x100 - sent.lapsed_x100),
        lapsed: lapsedText(t, sent.lapsed_x100),
      }),
    );
  }

  /** The record as it stands now, when it holds what was sent. */
  async function arrived(sent: LeaveYearEndCorrectionInput): Promise<EmployeeBalanceYear | 'absent' | 'unknown'> {
    const read = await callApi(() => leaveApi.balanceYear(client, employee.id));
    if (!read.ok) return 'unknown';
    return wasWritten(read.data, line, sent) ? read.data : 'absent';
  }

  async function submit(): Promise<boolean> {
    setRefusal(null);
    setFailure(null);
    const found = validateCorrection(line, values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    const input: LeaveYearEndCorrectionInput = {
      leave_type_code: line.leave_type_code,
      year_end: line.year_end,
      lapsed_x100: lapsed!,
      reason: values.reason.trim(),
    };
    setSaving(true);
    try {
      if (unsure) {
        const earlier = await arrived(unsure);
        if (earlier === 'unknown') {
          setRefusal('yearFix.unsure');
          return false;
        }
        // It arrived. Another number or reason typed since is a further correction, and is sent as one.
        if (earlier !== 'absent' && unsure.lapsed_x100 === input.lapsed_x100 && unsure.reason === input.reason) {
          done(earlier, unsure);
          return false;
        }
        setUnsure(null);
      }
      const outcome = await callApi(() => leaveApi.correctYearEnd(client, employee.id, input));
      if (outcome.ok) {
        done(outcome.data, input);
        return false;
      }
      if (isUnsure(outcome.failure)) {
        const look = await arrived(input);
        if (look === 'unknown') {
          setUnsure(input);
          setRefusal('yearFix.unsure');
        } else if (look === 'absent') setFailure(outcome.failure);
        else done(look, input);
        return false;
      }
      const fields = correctionFieldErrors(outcome.failure);
      setErrors(fields);
      if (Object.keys(fields).length > 0) return true;
      const key = correctionRefusal(outcome.failure);
      setRefusal(key);
      setFailure(key ? null : outcome.failure);
      return false;
    } finally {
      setSaving(false);
    }
  }

  return (
    <FormDialog
      title={t('yearFix.title', { name: employee.name })}
      description={t('yearFix.description', { type: typeName, date: dates.civil(line.year_end), held })}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('yearFix.submit')}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(refusal)}
        </InlineMessage>
      ) : null}
      <Field label={t('yearFix.lapsed')} required hint={t('yearFix.lapsedHint', words)} error={say(errors.lapsed)}>
        {(control) => (
          <Input
            {...control}
            name="lapsed"
            inputMode="decimal"
            dir="ltr"
            autoComplete="off"
            disabled={saving}
            value={values.lapsed}
            onChange={(event) => change({ lapsed: event.target.value })}
          />
        )}
      </Field>
      <dl className="grid grid-cols-2 gap-x-4 gap-y-1 rounded-card border border-border p-3 text-sm">
        <dt className="text-muted-foreground">{t('yearFix.carriedNow')}</dt>
        <dd className="text-end">{daysText(t, standing.kept_x100)}</dd>
        <dt className="text-muted-foreground">{t('yearFix.carriedAfter')}</dt>
        <dd className="text-end font-medium" aria-live="polite">
          {lapsed === null ? '—' : daysText(t, line.held_x100 - lapsed)}
        </dd>
      </dl>
      <Field label={t('yearFix.reason')} required hint={t('yearFix.reasonHint', words)} error={say(errors.reason)}>
        {(control) => (
          <Input {...control} name="reason" autoComplete="off" disabled={saving} value={values.reason} onChange={(event) => change({ reason: event.target.value })} />
        )}
      </Field>
      {line.pending_request_before ? <InlineMessage tone="info">{t('yearFix.pendingBefore')}</InlineMessage> : null}
      {later ? <InlineMessage tone="warning">{t('yearFix.later')}</InlineMessage> : null}
    </FormDialog>
  );
}
