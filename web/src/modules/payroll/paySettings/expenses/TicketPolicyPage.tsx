import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import type { TicketPayment, TicketPolicy } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { LeaveQuestion } from '../items/LeaveQuestion';
import { FactStrips, SettingsCard } from '../SettingsHead';
import { TicketCosts } from './TicketCosts';
import { type DraftErrors, type PolicyDraft, type PolicyField, MAX_MEMBERS, PAYMENTS, changedFields, checkDraft, draftOf, rebased, savePolicy } from './ticketPolicy';

export interface PartProps {
  policy: TicketPolicy;
  onPolicy: (policy: TicketPolicy) => void;
  /** Something is typed here that is not saved. */
  onTyped: (typed: boolean) => void;
}

/** The ticket policy of the company: who gets a ticket and when, and below it what one costs for each nationality. */
export function TicketPolicyPage({ policy, onPolicy }: Omit<PartProps, 'onTyped'>) {
  const { t } = usePayrollTranslation();
  const [typed, setTyped] = useState({ policy: false, cost: false });
  const [round, setRound] = useState(0);
  const guard = useLeaveGuard(typed.policy || typed.cost, '/admin/settings');
  const setPolicyTyped = useCallback((now: boolean) => setTyped((before) => ({ ...before, policy: now })), []);
  const setCostTyped = useCallback((now: boolean) => setTyped((before) => ({ ...before, cost: now })), []);
  return (
    <div key={round} className="flex flex-col gap-6">
      <SettingsCard id="ticket-policy" title={t('paySettings.expenses.ticket.settings')}>
        {policy.may_change ? <PolicyForm policy={policy} onPolicy={onPolicy} onTyped={setPolicyTyped} /> : <PolicyFacts policy={policy} />}
      </SettingsCard>
      <TicketCosts policy={policy} onPolicy={onPolicy} onTyped={setCostTyped} />
      <LeaveQuestion guard={guard} text={t('paySettings.expenses.ticket.leave')} onLeave={() => setRound((now) => now + 1)} />
    </div>
  );
}

/** A ticket every year is asked for and paid in the run. By the contract the server refuses the request (TICKET_BY_CONTRACT_OPEN). */
function ByContractNote({ pays }: { pays: TicketPolicy['pays'] | '' }) {
  const { t } = usePayrollTranslation();
  return pays === 'BY_CONTRACT' ? <InlineMessage>{t('paySettings.expenses.ticket.byContract')}</InlineMessage> : null;
}

function PolicyFacts({ policy }: { policy: TicketPolicy }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <p className="text-sm text-muted-foreground">{t('paySettings.expenses.ticket.readOnly')}</p>
      <FactStrips
        facts={[
          { label: t('paySettings.expenses.ticket.family'), value: t(policy.includes_family ? 'paySettings.expenses.ticket.yes' : 'paySettings.expenses.ticket.no') },
          ...(policy.includes_family ? [{ label: t('paySettings.expenses.ticket.members'), value: policy.max_family_members }] : []),
          { label: t('paySettings.expenses.ticket.pays'), value: t(policy.pays ? `paySettings.expenses.ticket.payment.${policy.pays}` : 'paySettings.expenses.ticket.notChosen') },
        ]}
      />
      <ByContractNote pays={policy.pays} />
    </>
  );
}

function PolicyForm({ policy, onPolicy, onTyped }: PartProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const form = useRef<HTMLFormElement>(null);
  const said = useRef<HTMLDivElement>(null);
  /** What is typed, and the policy it was typed over: the cost table may bring a newer one meanwhile. */
  const [typed, setTyped] = useState<{ draft: PolicyDraft; from: TicketPolicy } | null>(null);
  const [errors, setErrors] = useState<DraftErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<{ tone: 'success' | 'warning'; text: string } | null>(null);
  const dirty = typed !== null && changedFields(typed.draft, draftOf(typed.from)).length > 0;
  // Without a change of its own the form follows the newest policy.
  const current = typed && (dirty || typed.from === policy) ? typed : { draft: draftOf(policy), from: policy };
  const { draft: shown, from } = current;

  useEffect(() => {
    onTyped(dirty);
    return () => onTyped(false);
  }, [dirty, onTyped]);

  function change(next: Partial<PolicyDraft>) {
    setTyped({ draft: { ...shown, ...next }, from });
    setErrors((before) => Object.fromEntries(Object.entries(before).filter(([field]) => !(field in next))));
    setFailure(null);
    setNotice(null);
  }
  function reset() {
    setTyped(null);
    setErrors({});
    setFailure(null);
  }
  /** The buttons go away with the change: the focus goes to what is said, or to the first field. */
  const focusOn = (find: () => HTMLElement | null | undefined) => requestAnimationFrame(() => find()?.focus());

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || !dirty) return;
    setNotice(null);
    setFailure(null);
    const found = checkDraft(shown);
    setErrors(found);
    if (Object.keys(found).length > 0) return focusOn(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]'));
    setSaving(true);
    const outcome = await savePolicy(client, { from, now: policy }, shown);
    setSaving(false);
    if (outcome.kind === 'refused') setFailure(outcome.failure);
    else if (outcome.kind === 'saved') {
      onPolicy(outcome.item);
      reset();
      setNotice({ tone: 'success', text: t('paySettings.expenses.ticket.saved') });
      focusOn(() => said.current);
    } else if (outcome.kind === 'stale') {
      const { draft: next, taken } = rebased(shown, draftOf(from), draftOf(outcome.item));
      onPolicy(outcome.item);
      setTyped({ draft: next, from: outcome.item });
      setNotice({ tone: 'warning', text: t('paySettings.items.save.stale', { names: taken.map(label).join(t('paySettings.people.separator')) }) });
      focusOn(() => said.current);
    } else setNotice({ tone: 'warning', text: t(`paySettings.items.save.${outcome.kind}`) });
  }

  const label = (field: PolicyField) => t(`paySettings.expenses.ticket.${field}`);
  const error = (field: PolicyField) => (errors[field] ? (errors[field] === 'required' ? t('paySettings.items.required') : t(`paySettings.expenses.ticket.${errors[field]}`, { max: MAX_MEMBERS })) : undefined);

  return (
    <form ref={form} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
      <label className="flex items-center gap-3 self-start text-sm max-md:min-h-11">
        <Switch name="family" checked={shown.family} disabled={saving} onCheckedChange={(family) => change({ family })} />
        {label('family')}
      </label>
      <div className="grid gap-x-6 gap-y-4 md:grid-cols-2">
        {shown.family ? (
          <Field label={label('members')} hint={t('paySettings.expenses.ticket.membersHint', { max: MAX_MEMBERS })} required error={error('members')}>
            {(control) => <Input {...control} name="members" inputMode="numeric" value={shown.members} disabled={saving} onChange={({ target }) => change({ members: target.value })} />}
          </Field>
        ) : null}
        <Field label={label('pays')} required error={error('pays')}>
          {(control) => (
            <Select {...control} name="pays" value={shown.pays} disabled={saving} onChange={({ target }) => change({ pays: target.value as TicketPayment })}>
              {shown.pays ? null : <option value="">{t('paySettings.expenses.ticket.choose')}</option>}
              {PAYMENTS.map((pays) => (
                <option key={pays} value={pays}>
                  {t(`paySettings.expenses.ticket.payment.${pays}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      <ByContractNote pays={shown.pays} />
      <div ref={said} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {notice ? <InlineMessage tone={notice.tone}>{notice.text}</InlineMessage> : null}
      </div>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {dirty || saving ? (
        <div className="flex flex-wrap items-center gap-3">
          <Button type="submit" className="max-md:h-11" disabled={saving}>
            {saving ? t('paySettings.expenses.saving') : t('paySettings.expenses.save')}
          </Button>
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11"
            disabled={saving}
            onClick={() => {
              reset();
              setNotice(null);
              focusOn(() => form.current?.querySelector<HTMLElement>('[name="family"]'));
            }}
          >
            {t('paySettings.cancel')}
          </Button>
        </div>
      ) : null}
    </form>
  );
}
