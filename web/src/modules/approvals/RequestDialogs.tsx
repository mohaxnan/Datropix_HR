import { PlusIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import {
  COMMENT_MAX,
  type FactRow,
  type FactRowErrors,
  MAX_FACTS,
  commentError,
  factsToRows,
  rowsToFacts,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import { type ApprovalRequest, type Decision, type FormField, asApiObject } from './approvalsTypes';
import { FormDialog } from './approvalsUi';
import { type AnswerErrors, type FormValues, serverAnswerErrors, toAnswers, valuesFromAnswers } from './designer/formModel';
import { SentForLine } from './forWhom';
import { LoanPaperLink, RequestFactsLine } from './requestFactsUi';
import { SeenAmount, useSeenAmount } from './SeenAmount';
import { type Refusal, refusalOf } from './standIn';
import { type FactsSource, RecordFacts, UnknownFacts } from './resubmitFacts';
import { RequestFormFields } from './designer/RequestFormFields';
import { useApprovalsTranslation } from './useApprovalsTranslation';

function CommentField({
  label,
  hint,
  value,
  onChange,
  error,
  required,
}: {
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  error?: string;
  required?: boolean;
}) {
  return (
    <Field label={label} hint={hint} error={error} required={required}>
      {(control) => (
        <textarea
          {...control}
          name="comment"
          rows={3}
          maxLength={COMMENT_MAX}
          className="min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </Field>
  );
}

/** Rows of `name = value` facts (flat, no names or ID numbers — the hint says so). */
function FactsEditor({
  rows,
  errors,
  onChange,
}: {
  rows: FactRow[];
  errors: FactRowErrors;
  onChange: (rows: FactRow[]) => void;
}) {
  const { t } = useApprovalsTranslation();
  const hintId = useId();
  const set = (index: number, field: keyof FactRow, value: string) =>
    onChange(rows.map((row, i) => (i === index ? { ...row, [field]: value } : row)));
  return (
    <fieldset className="flex flex-col gap-3" aria-describedby={hintId}>
      <legend className="text-sm font-medium">{t('submit.facts')}</legend>
      <p id={hintId} className="text-xs text-muted-foreground">
        {t('submit.factsHint')}
      </p>
      {rows.map((row, index) => (
        <div key={index} className="flex items-start gap-2">
          <Field className="flex-1" label={t('submit.factName')} error={errors[index]?.name ? t(errors[index]!.name!) : undefined}>
            {(control) => (
              <Input {...control} name={`fact-name-${index}`} dir="ltr" autoComplete="off" value={row.name} onChange={(e) => set(index, 'name', e.target.value)} />
            )}
          </Field>
          <Field className="flex-1" label={t('submit.factValue')} error={errors[index]?.value ? t(errors[index]!.value!) : undefined}>
            {(control) => (
              <Input {...control} name={`fact-value-${index}`} autoComplete="off" value={row.value} onChange={(e) => set(index, 'value', e.target.value)} />
            )}
          </Field>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="mt-6"
            aria-label={t('submit.removeFact', { n: index + 1 })}
            onClick={() => onChange(rows.filter((_, i) => i !== index))}
          >
            <Trash2Icon aria-hidden="true" />
          </Button>
        </div>
      ))}
      {rows.length < MAX_FACTS ? (
        <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => onChange([...rows, { name: '', value: '' }])}>
          <PlusIcon aria-hidden="true" />
          {t('submit.addFact')}
        </Button>
      ) : null}
    </fieldset>
  );
}

/**
 * An action that was offered is refused without a reason of its own: decided, cancelled or given away meanwhile (a
 * finished step answers a decision with a plain 403), or the right is gone.
 */
const movedOn = ({ kind, code, details }: ApiFailure) => details.length === 0 && (kind === 'denied' || code === 'CONFLICT' || code === 'NOT_FOUND');

/** Says so and leads to the present state. What was typed stays readable until then. */
function MovedOn({ text, onStale }: { text: string; onStale: () => void }) {
  const { t } = useApprovalsTranslation();
  return (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1 basis-48">{text}</span>
      <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={onStale}>
        {t('remind.refresh')}
      </Button>
    </InlineMessage>
  );
}

/** Approve / reject / return. Reject and return need a reason; a stale `activation` → conflict text. */
export function DecisionDialog({
  request,
  decision,
  label,
  about,
  waits = false,
  onClose,
  onStale,
  onDecided,
}: {
  request: ApprovalRequest;
  decision: Decision;
  /** What he decides on, where the page knows it better than the one line of the request. */
  about?: ReactNode;
  /** That is not known yet: nothing can be confirmed. */
  waits?: boolean;
  /** "#1A2B3C4D" — for the title. */
  label: string;
  onClose: () => void;
  /** Reads the present state, after a refusal: the request has moved on, or what its page offers no longer holds. */
  onStale: () => void;
  onDecided: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [comment, setComment] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  /** It stays so when a later try fails for another reason. */
  const [wasRefused, setWasRefused] = useState(false);
  const required = decision !== 'APPROVE';
  const pays = useSeenAmount(request, decision === 'APPROVE');
  const key = decision === 'APPROVE' ? 'approve' : decision === 'REJECT' ? 'reject' : 'return';
  const confirmKey = decision === 'APPROVE' ? 'confirmApprove' : decision === 'REJECT' ? 'confirmReject' : 'confirmReturn';

  async function submit(): Promise<boolean> {
    setFailure(null);
    setRefusal(null);
    const found = commentError(comment, required);
    setError(found);
    if (found) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.decide(client, request.id, {
        decision,
        activation: request.activation,
        comment: comment.trim() || null,
        ...pays.body,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onDecided(outcome.data);
      return false;
    }
    // Somebody who was given the step may still not decide it (T-0206): that is no "changed meanwhile".
    const known = outcome.failure.code === 'CONFLICT' ? refusalOf(outcome.failure, 'you') : null;
    setWasRefused((before) => before || outcome.failure.code === 'CONFLICT' || movedOn(outcome.failure));
    if (known?.amount) pays.reload();
    if (known && !known.stale) setRefusal(known);
    else if (outcome.failure.code === 'CONFLICT') setRefusal({ key: 'approvals:detail.conflict', at: 'form', stale: true });
    else if (movedOn(outcome.failure)) setRefusal({ key: 'approvals:detail.moved', at: 'form', stale: true });
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={`${t(`decide.${key}Title`)} ${label}`}
      description={t('decide.noUndo')}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={wasRefused ? onStale : onClose}
      hideSubmit={refusal?.stale}
      submitDisabled={waits || pays.waits}
      onSubmit={submit}
      submitLabel={t(`decide.${confirmKey}`)}
      submitVariant={decision === 'REJECT' ? 'destructive' : 'default'}
    >
      {refusal?.stale ? (
        <MovedOn text={t(refusal.key)} onStale={onStale} />
      ) : refusal ? (
        <InlineMessage tone="warning" role="alert">
          {t(refusal.amount && pays.hidden ? 'approvals:decide.amountHidden' : refusal.key)} {refusal.consent ? <LoanPaperLink request={request} /> : null}
        </InlineMessage>
      ) : null}
      <SentForLine request={request} className="text-sm font-medium" />
      {about ?? <RequestFactsLine request={request} className="text-sm font-medium" />}
      <SeenAmount of={pays} />
      <CommentField
        label={required ? t('decide.commentRequired') : t('decide.commentOptional')}
        hint={required ? t('decide.commentRequiredHint') : undefined}
        value={comment}
        onChange={(value) => {
          setComment(value);
          if (error) setError(undefined);
        }}
        error={error ? t(error) : undefined}
        required={required}
      />
    </FormDialog>
  );
}

/** Server detail code: the caller is the employee the penalty request is about (T-0136). */
const OWN_PENALTY_CANCEL = 'OWN_VIOLATION_CANCEL';

export function CancelDialog({
  request,
  onClose,
  onStale,
  onCancelled,
}: {
  request: Pick<ApprovalRequest, 'id'>;
  onClose: () => void;
  /** Reads the present state, after a refusal that says the request has moved on. */
  onStale: () => void;
  onCancelled: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [comment, setComment] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [ownPenalty, setOwnPenalty] = useState(false);
  const [moved, setMoved] = useState(false);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setOwnPenalty(false);
    const found = commentError(comment, false);
    setError(found);
    if (found) return true;
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.cancelRequest(client, request.id, comment.trim() || null));
    setSaving(false);
    if (outcome.ok) {
      onCancelled(outcome.data);
      return false;
    }
    // T-0136: nobody cancels the penalty request of a violation about himself.
    if (outcome.failure.details.some((detail) => detail.code === OWN_PENALTY_CANCEL)) {
      setOwnPenalty(true);
      return false;
    }
    if (movedOn(outcome.failure)) setMoved(true);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('detail.cancelTitle')}
      description={t('detail.cancelConfirm')}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={moved ? onStale : onClose}
      hideSubmit={moved}
      onSubmit={submit}
      submitLabel={t('detail.cancel')}
      submitVariant="destructive"
    >
      {moved ? <MovedOn text={t('detail.moved')} onStale={onStale} /> : null}
      {ownPenalty ? (
        <InlineMessage tone="danger" role="alert">
          {t('detail.ownPenaltyCancel')}
        </InlineMessage>
      ) : null}
      <CommentField label={t('decide.commentOptional')} value={comment} onChange={setComment} error={error ? t(error) : undefined} />
    </FormDialog>
  );
}

/** Server detail code: the record is corrected and sent again as a new request (T-0185, payroll run). */
const SENT_FROM_RECORD = 'SENT_FROM_RECORD';

/**
 * A RETURNED request back into approval: a note, plus new facts (a company-defined type without a form)
 * or the corrected answers of its own form version (T-0147, prefilled; s383-7). The facts of a built-in
 * type are its record's: shown, never edited or sent (T-0186).
 */
export function ResubmitDialog({
  request,
  facts: source,
  mayCancel = true,
  onRetryType,
  formFields = [],
  answers = null,
  onClose,
  onStale,
  onResubmitted,
}: {
  request: ApprovalRequest;
  /** Where the request's facts come from ({@link FactsSource}). */
  facts: FactsSource;
  /** The type lets its requester cancel (T-0147 `requester_can_cancel`). */
  mayCancel?: boolean;
  /** Reads the request type again, when it could not be read. */
  onRetryType?: () => void;
  /** The fields of the request's own form version; empty = no form. */
  formFields?: readonly FormField[];
  /** The current answers (prefilled). */
  answers?: Record<string, unknown> | null;
  onClose: () => void;
  /** Reads the present state, after a refusal that says the request has moved on. */
  onStale: () => void;
  onResubmitted: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const fields = formFields.filter((field) => field.key);
  const withForm = fields.length > 0;
  const withFacts = source === 'requester';
  const [rows, setRows] = useState<FactRow[]>(() => factsToRows(request.facts as Record<string, unknown>));
  const [values, setValues] = useState<FormValues>(() => valuesFromAnswers(fields, answers));
  const [answerErrors, setAnswerErrors] = useState<AnswerErrors>({});
  const [comment, setComment] = useState('');
  const [errors, setErrors] = useState<{ comment?: string; facts: FactRowErrors }>({ facts: [] });
  const [fromRecord, setFromRecord] = useState(false);
  const [moved, setMoved] = useState<'detail.moved' | 'resubmit.typeOff' | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const facts = rowsToFacts(rows);
    const found = { comment: commentError(comment, false), facts: withFacts ? facts.errors : [] };
    const corrected = withForm ? toAnswers(fields, values, today) : null;
    setErrors(found);
    setAnswerErrors(corrected?.errors ?? {});
    if (found.comment || (withFacts && facts.hasErrors) || (corrected && Object.keys(corrected.errors).length > 0)) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.resubmitRequest(client, request.id, {
        comment: comment.trim() || null,
        ...(withFacts ? { facts: asApiObject(facts.facts) } : {}),
        ...(corrected ? { answers: asApiObject(corrected.answers) } : {}),
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onResubmitted(outcome.data);
      return false;
    }
    if (outcome.failure.details.some((detail) => detail.field === 'request_type_code' && detail.code === SENT_FROM_RECORD)) {
      setFromRecord(true);
      return false;
    }
    if (outcome.failure.details.some((detail) => detail.field === 'request_type_code' && detail.code === 'NOT_FOUND')) {
      setMoved('resubmit.typeOff');
      return false;
    }
    const fromServer = serverAnswerErrors(outcome.failure.details, 'answers', fields);
    if (Object.keys(fromServer).length > 0) {
      setAnswerErrors(fromServer);
      return true;
    }
    if (movedOn(outcome.failure)) setMoved('detail.moved');
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      wide={withForm}
      title={t(withForm || withFacts ? 'detail.resubmitTitle' : 'resubmit.title')}
      description={t('detail.resubmitDescription')}
      saving={saving}
      failure={failure}
      hasErrors={!!errors.comment || errors.facts.some((e) => e.name || e.value) || Object.keys(answerErrors).length > 0}
      onClose={moved ? onStale : onClose}
      hideSubmit={!!moved}
      onSubmit={submit}
      submitLabel={t('submit.submit')}
    >
      {moved ? <MovedOn text={t(moved)} onStale={onStale} /> : null}
      {fromRecord ? (
        <InlineMessage tone="danger" role="alert">
          {t('detail.sentFromRecord')}
        </InlineMessage>
      ) : null}
      {source === 'record' ? <RecordFacts request={request} mayCancel={mayCancel} /> : null}
      {source === 'loading' || source === 'unknown' ? <UnknownFacts loading={source === 'loading'} onRetry={onRetryType} /> : null}
      {withForm ? (
        <RequestFormFields
          fields={fields}
          values={values}
          errors={answerErrors}
          today={today}
          requestId={request.id}
          onChange={(key, value) => {
            setValues((prev) => ({ ...prev, [key]: value }));
            if (answerErrors[key]) setAnswerErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([k]) => k !== key)));
          }}
        />
      ) : null}
      {withFacts ? <FactsEditor rows={rows} errors={errors.facts} onChange={setRows} /> : null}
      <CommentField
        label={t('decide.commentOptional')}
        value={comment}
        onChange={setComment}
        error={errors.comment ? t(errors.comment) : undefined}
      />
    </FormDialog>
  );
}
