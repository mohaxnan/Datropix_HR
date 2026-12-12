import { PlusIcon, Trash2Icon } from 'lucide-react';
import { useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import {
  COMMENT_MAX,
  type FactRow,
  type FactRowErrors,
  MAX_FACTS,
  commentError,
  factsToRows,
  isUuid,
  rowsToFacts,
  serverFieldErrors,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import { type ApprovalRequest, type Decision, type RequestType, asApiObject } from './approvalsTypes';
import { CheckboxField, FormDialog, usePick } from './approvalsUi';
import { MemberField, useDirectory } from './pickers';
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

/** New request: a type the user may submit, optional subject (on behalf), and facts. */
export function SubmitDialog({
  types,
  onClose,
  onSubmitted,
}: {
  types: readonly RequestType[];
  onClose: () => void;
  onSubmitted: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const mayOnBehalf = permissions.can(PERMISSION.approvalsSubmitOnBehalf);
  const [typeCode, setTypeCode] = useState(types.length === 1 ? types[0]!.code : '');
  const [onBehalf, setOnBehalf] = useState(false);
  const [subject, setSubject] = useState('');
  const [rows, setRows] = useState<FactRow[]>([]);
  const [errors, setErrors] = useState<{ type?: string; subject?: string; facts: FactRowErrors }>({ facts: [] });
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const type = types.find((candidate) => candidate.code === typeCode);
  const canOnBehalf = mayOnBehalf && !!type && type.submit_mode !== 'SELF';
  const selfOnly = !!type && type.submit_mode === 'ON_BEHALF';
  const behalf = selfOnly || (canOnBehalf && onBehalf);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const facts = rowsToFacts(rows);
    const found = {
      type: typeCode ? undefined : 'approvals:form.required',
      subject: behalf && !subject.trim() ? 'approvals:form.required' : behalf && !isUuid(subject) ? 'approvals:picker.uuidInvalid' : undefined,
      facts: facts.errors,
    };
    setErrors(found);
    if (found.type || found.subject || facts.hasErrors) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.submitRequest(client, {
        request_type_code: typeCode,
        subject_ref: behalf ? subject.trim().toLowerCase() : null,
        facts: Object.keys(facts.facts).length > 0 ? asApiObject(facts.facts) : null,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['request_type_code', 'subject_ref'] as const);
    setErrors({ type: server.request_type_code, subject: server.subject_ref, facts: [] });
    setFailure(outcome.failure);
    return !!(server.request_type_code || server.subject_ref);
  }

  return (
    <FormDialog
      title={t('submit.title')}
      description={t('submit.description')}
      saving={saving}
      failure={failure}
      hasErrors={!!errors.type || !!errors.subject || errors.facts.some((e) => e.name || e.value)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('submit.submit')}
    >
      <Field label={t('submit.type')} required error={errors.type ? t(errors.type) : undefined}>
        {(control) => (
          <Select {...control} name="request_type_code" value={typeCode} onChange={(e) => setTypeCode(e.target.value)}>
            <option value="">{t('submit.chooseType')}</option>
            {types.map((option) => (
              <option key={option.id} value={option.code}>
                {pick(option.name_ar, option.name_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {canOnBehalf && !selfOnly ? (
        <CheckboxField name="on_behalf" label={t('submit.onBehalf')} checked={onBehalf} onChange={setOnBehalf} />
      ) : null}
      {behalf ? (
        <SubjectField value={subject} onChange={setSubject} error={errors.subject ? t(errors.subject) : undefined} />
      ) : null}
      <FactsEditor rows={rows} errors={errors.facts} onChange={setRows} />
    </FormDialog>
  );
}

/** The subject picker: mounted only when submitting on behalf, so most users never load the user list. */
function SubjectField({ value, onChange, error }: { value: string; onChange: (value: string) => void; error?: string }) {
  const { t } = useApprovalsTranslation();
  const { members } = useDirectory();
  return (
    <MemberField name="subject_ref" label={t('submit.subject')} value={value} onChange={onChange} members={members} required error={error} />
  );
}

/** Approve / reject / return. Reject and return need a reason; a stale `activation` → conflict text. */
export function DecisionDialog({
  request,
  decision,
  label,
  onClose,
  onDecided,
}: {
  request: ApprovalRequest;
  decision: Decision;
  /** "#1A2B3C4D" — for the title. */
  label: string;
  onClose: () => void;
  onDecided: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [comment, setComment] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [conflict, setConflict] = useState(false);
  const required = decision !== 'APPROVE';
  const key = decision === 'APPROVE' ? 'approve' : decision === 'REJECT' ? 'reject' : 'return';
  const confirmKey = decision === 'APPROVE' ? 'confirmApprove' : decision === 'REJECT' ? 'confirmReject' : 'confirmReturn';

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = commentError(comment, required);
    setError(found);
    if (found) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.decide(client, request.id, {
        decision,
        activation: request.activation,
        comment: comment.trim() || null,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onDecided(outcome.data);
      return false;
    }
    if (outcome.failure.code === 'CONFLICT') setConflict(true);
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
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`decide.${confirmKey}`)}
      submitVariant={decision === 'REJECT' ? 'destructive' : 'default'}
    >
      {conflict ? (
        <InlineMessage tone="warning" role="alert">
          {t('detail.conflict')}
        </InlineMessage>
      ) : null}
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
  onCancelled,
}: {
  request: ApprovalRequest;
  onClose: () => void;
  onCancelled: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [comment, setComment] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [ownPenalty, setOwnPenalty] = useState(false);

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
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('detail.cancelTitle')}
      description={t('detail.cancelConfirm')}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('detail.cancel')}
      submitVariant="destructive"
    >
      {ownPenalty ? (
        <InlineMessage tone="danger" role="alert">
          {t('detail.ownPenaltyCancel')}
        </InlineMessage>
      ) : null}
      <CommentField label={t('decide.commentOptional')} value={comment} onChange={setComment} error={error ? t(error) : undefined} />
    </FormDialog>
  );
}

/** A RETURNED request back into approval: new facts (prefilled) and a note. */
export function ResubmitDialog({
  request,
  onClose,
  onResubmitted,
}: {
  request: ApprovalRequest;
  onClose: () => void;
  onResubmitted: (request: ApprovalRequest) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [rows, setRows] = useState<FactRow[]>(() => factsToRows(request.facts as Record<string, unknown>));
  const [comment, setComment] = useState('');
  const [errors, setErrors] = useState<{ comment?: string; facts: FactRowErrors }>({ facts: [] });
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const facts = rowsToFacts(rows);
    const found = { comment: commentError(comment, false), facts: facts.errors };
    setErrors(found);
    if (found.comment || facts.hasErrors) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.resubmitRequest(client, request.id, { comment: comment.trim() || null, facts: asApiObject(facts.facts) }),
    );
    setSaving(false);
    if (outcome.ok) {
      onResubmitted(outcome.data);
      return false;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('detail.resubmitTitle')}
      description={t('detail.resubmitDescription')}
      saving={saving}
      failure={failure}
      hasErrors={!!errors.comment || errors.facts.some((e) => e.name || e.value)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('submit.submit')}
    >
      <FactsEditor rows={rows} errors={errors.facts} onChange={setRows} />
      <CommentField
        label={t('decide.commentOptional')}
        value={comment}
        onChange={setComment}
        error={errors.comment ? t(errors.comment) : undefined}
      />
    </FormDialog>
  );
}
