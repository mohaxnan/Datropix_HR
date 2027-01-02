import { ArrowLeftRightIcon, UserCheckIcon } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { approvalsApi } from './approvalsApi';
import type { ApprovalRequest, Decision, Member, RequestDetail } from './approvalsTypes';
import { FormDialog, useMemberLabel, useMyMembershipId, usePersonLabel, useRoleName, useRoleNamesFor } from './approvalsUi';
import { LoanPaperLink } from './requestFactsUi';
import { SeenAmount, useSeenAmount } from './SeenAmount';
import { REASON_MAX, REASON_MIN, type Refusal, allMembers, reasonError, refusalOf } from './standIn';
import { useApprovalsTranslation } from './useApprovalsTranslation';

const DECISIONS = ['APPROVE', 'RETURN', 'REJECT'] as const satisfies readonly Decision[];

interface Props {
  detail: RequestDetail;
  onDone: (text: string) => void;
  /** Reads the request again, after a refusal that says it has moved on. */
  onStale: () => void;
}

/**
 * The approver is away and delegated nothing (T-0206, slice 3): give this one step to somebody else, or decide it in
 * his place. For whom the server allows it (`can_act_for`), and apart from a decision of one's own.
 */
export function AwayApprover({ detail, onDone, onStale }: Props) {
  const { t } = useApprovalsTranslation();
  const id = useId();
  const approver = useApprover(detail.request);
  const [dialog, setDialog] = useState<'handOver' | 'decideFor' | null>(null);
  const done = (text: string) => {
    setDialog(null);
    onDone(text);
  };
  const stale = () => {
    setDialog(null);
    onStale();
  };
  const props = { request: detail.request, approver, onClose: () => setDialog(null), onDone: done, onStale: stale };
  return (
    <section aria-labelledby={id} className="mt-6 flex flex-col gap-3 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={id} className="text-base font-semibold">
        {t('away.title')}
      </h2>
      <p className="text-sm text-muted-foreground">{t('away.about', { approver })}</p>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" className="max-sm:h-11" onClick={() => setDialog('handOver')}>
          <ArrowLeftRightIcon aria-hidden="true" />
          {t('away.handOver.action')}
        </Button>
        <Button type="button" variant="outline" className="max-sm:h-11" onClick={() => setDialog('decideFor')}>
          <UserCheckIcon aria-hidden="true" />
          {t('away.decideFor.action')}
        </Button>
      </div>
      {dialog === 'handOver' ? <HandOverDialog {...props} /> : null}
      {dialog === 'decideFor' ? <DecideForDialog {...props} /> : null}
    </section>
  );
}

/** Whom the step waits for: a person by his name, else the role. */
function useApprover(request: ApprovalRequest): string {
  const { t } = useApprovalsTranslation();
  const member = useMemberLabel();
  const roleName = useRoleName(useRoleNamesFor([request.assignee_role_code]));
  return request.assignee_membership_id
    ? member(request.assignee_membership_id, request.assignee, t('history.unnamed.approver'))
    : roleName(request.assignee_role_code);
}

interface DialogProps {
  request: ApprovalRequest;
  approver: string;
  onClose: () => void;
  onDone: (text: string) => void;
  onStale: () => void;
}

/** What both dialogs do with the answer: done, a sentence at its place, or the general failure. */
function useStandIn(who: 'you' | 'them') {
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  async function send(call: () => Promise<CallOutcome<ApprovalRequest>>, done: (request: ApprovalRequest) => void, onAmount?: () => void): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    const outcome = await call();
    setSaving(false);
    if (outcome.ok) {
      done(outcome.data);
      return false;
    }
    const known = refusalOf(outcome.failure, who);
    setRefusal(known);
    if (known?.amount) onAmount?.();
    if (!known) setFailure(outcome.failure);
    return known !== null && known.at !== 'form';
  }
  return { saving, failure, refusal, clear: () => setRefusal(null), send };
}

/** A refusal about the step or the one who acts; with the way to the present state when the request moved on. */
function RefusalMessage({ refusal, request, onStale }: { refusal: Refusal | null; request: ApprovalRequest; onStale: () => void }) {
  const { t } = useApprovalsTranslation();
  if (refusal?.at !== 'form') return null;
  return (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1 basis-48">
        {t(refusal.key)} {refusal.consent ? <LoanPaperLink request={request} /> : null}
      </span>
      {refusal.stale ? (
        <Button type="button" size="sm" variant="outline" onClick={onStale}>
          {t('remind.refresh')}
        </Button>
      ) : null}
    </InlineMessage>
  );
}

function ReasonField({ value, error, onChange }: { value: string; error?: string; onChange: (value: string) => void }) {
  const { t } = useApprovalsTranslation();
  return (
    <Field label={t('away.reason')} hint={t('away.reasonHint', { min: REASON_MIN, max: REASON_MAX })} error={error} required>
      {(control) => (
        <textarea
          {...control}
          name="reason"
          rows={3}
          maxLength={REASON_MAX}
          className="min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </Field>
  );
}

function HandOverDialog({ request, approver, onClose, onDone, onStale }: DialogProps) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const me = useMyMembershipId();
  const { saving, failure, refusal, clear, send } = useStandIn('them');
  const [to, setTo] = useState('');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ to?: string; reason?: string }>({});
  const [people, setPeople] = useState<CallOutcome<Member[]> | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;
    setPeople(null);
    void allMembers((cursor) => callApi(() => approvalsApi.listUsers(client, cursor))).then((outcome) => {
      if (active) setPeople(outcome);
    });
    return () => {
      active = false;
    };
  }, [client, attempt]);

  // Not himself, not the one who is away, not whom it is about, and nobody who could not decide it anyway.
  const subject = request.subject?.id ?? null;
  const never = [me, request.assignee_membership_id, request.requester_membership_id];
  const options = (people?.ok ? people.data : []).filter((one) => one.status === 'ACTIVE' && one.roles.length > 0 && !never.includes(one.membership_id) && !(subject && one.employee?.id === subject));
  const label = useOptionLabel(options);

  async function submit(): Promise<boolean> {
    const wrong = reasonError(reason);
    const found = { to: to ? undefined : t('away.handOver.choose'), reason: wrong ? t(wrong, { min: REASON_MIN, max: REASON_MAX }) : undefined };
    setErrors(found);
    clear();
    if (found.to || found.reason) return true;
    const name = label(options.find((one) => one.membership_id === to)!);
    return send(
      () => callApi(() => approvalsApi.handOver(client, request.id, { to_membership_id: to, activation: request.activation, reason: reason.trim() })),
      () => onDone(t('away.handOver.done', { name })),
    );
  }

  const personError = errors.to ?? (refusal?.at === 'person' ? t(refusal.key) : undefined);
  return (
    <FormDialog
      title={t('away.handOver.title')}
      description={`${t('away.handOver.description', { approver })} ${t('away.told', { approver })}`}
      saving={saving}
      failure={failure}
      hasErrors={!!personError || !!errors.reason || refusal?.at === 'reason'}
      onClose={refusal?.stale ? onStale : onClose}
      onSubmit={submit}
      submitLabel={t('away.handOver.action')}
      hideSubmit={people !== null && !people.ok}
    >
      <RefusalMessage refusal={refusal} request={request} onStale={onStale} />
      {people !== null && !people.ok ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
          <span className="flex-1 basis-48">{t(people.failure.kind === 'denied' ? 'away.handOver.listDenied' : 'away.handOver.listFailed')}</span>
          {people.failure.kind === 'denied' ? null : (
            <Button type="button" size="sm" variant="outline" onClick={() => setAttempt((n) => n + 1)}>
              {t('remind.refresh')}
            </Button>
          )}
        </InlineMessage>
      ) : (
        <Field label={t('away.handOver.to')} error={personError} required>
          {(control) => (
            <Select
              {...control}
              name="to_membership_id"
              value={to}
              disabled={people === null}
              onChange={(event) => {
                setTo(event.target.value);
                setErrors((prev) => ({ ...prev, to: undefined }));
                clear();
              }}
            >
              <option value="">{t(people === null ? 'fact.loading' : 'picker.member')}</option>
              {options.map((one) => (
                <option key={one.membership_id} value={one.membership_id}>
                  {label(one)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <ReasonField
        value={reason}
        error={errors.reason ?? (refusal?.at === 'reason' ? t(refusal.key, { min: REASON_MIN, max: REASON_MAX }) : undefined)}
        onChange={(value) => {
          setReason(value);
          setErrors((prev) => ({ ...prev, reason: undefined }));
        }}
      />
    </FormDialog>
  );
}

/** "Name · number (roles)"; a user without an employee record by his roles. Never an id. */
function useOptionLabel(members: readonly Member[]) {
  const { t } = useApprovalsTranslation();
  const person = usePersonLabel();
  const roleName = useRoleName(useRoleNamesFor(members.flatMap((one) => one.roles.map((role) => role.role_code))));
  return (one: Member): string =>
    t('picker.personRoles', {
      name: one.employee ? person(one.employee) : t('history.unnamed.user'),
      roles: [...new Set(one.roles.map((role) => roleName(role.role_code)))].join(t('fact.separator')),
    });
}

function DecideForDialog({ request, approver, onClose, onDone, onStale }: DialogProps) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const errorId = useId();
  const { saving, failure, refusal, clear, send } = useStandIn('you');
  // Nothing is chosen beforehand: a decision in another's place is never the result of a quick second press.
  const [decision, setDecision] = useState<Decision | null>(null);
  const pays = useSeenAmount(request, decision === 'APPROVE');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ decision?: string; reason?: string }>({});

  async function submit(): Promise<boolean> {
    const wrong = reasonError(reason);
    const found = { decision: decision ? undefined : t('away.decideFor.choose'), reason: wrong ? t(wrong, { min: REASON_MIN, max: REASON_MAX }) : undefined };
    setErrors(found);
    clear();
    if (!decision || found.reason) return true;
    return send(
      () => callApi(() => approvalsApi.decideFor(client, request.id, { decision, activation: request.activation, reason: reason.trim(), ...(decision === 'APPROVE' ? pays.body : {}) })),
      () => onDone(t(`away.decideFor.done_${decision}`, { approver })),
      pays.reload,
    );
  }

  return (
    <FormDialog
      title={t('away.decideFor.title')}
      description={`${t('away.decideFor.description', { approver })} ${t('away.told', { approver })} ${t('decide.noUndo')}`}
      saving={saving}
      failure={failure}
      hasErrors={!!errors.decision || !!errors.reason || refusal?.at === 'reason'}
      onClose={refusal?.stale || refusal?.amount ? onStale : onClose}
      onSubmit={submit}
      submitDisabled={pays.waits}
      submitLabel={t('away.decideFor.confirm')}
      submitVariant={decision === 'REJECT' ? 'destructive' : 'default'}
    >
      <RefusalMessage refusal={refusal?.amount && pays.hidden ? { ...refusal, key: 'approvals:decide.amountHidden' } : refusal} request={request} onStale={onStale} />
      <fieldset aria-describedby={errors.decision ? errorId : undefined} className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">
          {t('away.decideFor.decision')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {DECISIONS.map((one) => (
          <label key={one} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name="decision"
              className="size-4 accent-primary"
              aria-invalid={errors.decision ? true : undefined}
              checked={decision === one}
              onChange={() => {
                setDecision(one);
                setErrors((prev) => ({ ...prev, decision: undefined }));
              }}
            />
            {t(one === 'APPROVE' ? 'decide.approve' : one === 'RETURN' ? 'decide.return' : 'decide.reject')}
          </label>
        ))}
        {errors.decision ? (
          <p id={errorId} className="text-xs font-medium text-danger-fg">
            {errors.decision}
          </p>
        ) : null}
      </fieldset>
      <SeenAmount of={pays} />
      <ReasonField
        value={reason}
        error={errors.reason ?? (refusal?.at === 'reason' ? t(refusal.key, { min: REASON_MIN, max: REASON_MAX }) : undefined)}
        onChange={(value) => {
          setReason(value);
          setErrors((prev) => ({ ...prev, reason: undefined }));
        }}
      />
    </FormDialog>
  );
}
