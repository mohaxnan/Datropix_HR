import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingSpinner, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { InfoMark, InfoMarkClose } from '@/components/ui/info-mark';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { loansApi } from '@/modules/loans/loansApi';
import type { LoanPolicyEntity, LoanScopePolicy } from '@/modules/loans/loanTypes';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import { CHOICES, i18nKeyOf } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { FactStrips } from '../SettingsHead';
import { ENTITY_FIELDS, type EntityDrafts, type EntityField, isInherited, keepingOnly, ownFields, saveEntityPolicy, statedWith } from './entityPolicy';
import { useItemName } from './itemName';
import { LOAN_FIELDS, wageOption } from './loanPolicy';

const MOST_WAGES = LOAN_FIELDS[0].max;
const keyOf = (field: EntityField) => `loans.${field}`;
type Notice = { tone: 'success' | 'warning'; text: string };
type Change = {
  fields: readonly EntityField[];
  draft?: EntityDrafts;
  stated: (now: LoanScopePolicy) => ReturnType<typeof statedWith> | null;
  /** What is said once it is saved. */
  done: string;
};

interface Props {
  entity: LoanPolicyEntity;
  /** The head of the policy; what it is given stands behind its mark. */
  heading: (about: ReactNode) => ReactNode;
  /** A save is under way. */
  onBusy: (busy: boolean) => void;
  /** What the entity states has changed. */
  onSaved: () => void;
}

/** The loan rules one legal entity can have of its own, and which of them are the company's (T-0280 S4c). */
export function EntityPolicyForm(props: Props) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => loansApi.policyOfEntity(client, props.entity.id), [client, props.entity.id]);
  if (state.status === 'loading') return <LoadingSpinner />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  return <Form {...props} policy={state.data} onPolicy={setData} />;
}

function Form({ entity, policy, onPolicy, heading, onBusy, onSaved }: Props & { policy: LoanScopePolicy; onPolicy: (policy: LoanScopePolicy) => void }) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const form = useRef<HTMLFormElement>(null);
  /** What is chosen and not answered yet. */
  const [drafts, setDrafts] = useState<EntityDrafts>({});
  const [waiting, setWaiting] = useState(0);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  // One save after the other, each from the answer of the one before it.
  const line = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef(policy);

  const name = nameOf(entity);
  const own = ownFields(policy);
  const saving = waiting > 0;
  const label = (field: EntityField) =>
    field === 'wage_basis' ? t('paySettings.loans.wageBasis') : field === 'one_active' ? t('paySettings.loans.several') : ta(`settings.key.${i18nKeyOf(keyOf(field))}.label`);
  const names = (fields: readonly EntityField[]) => fields.map((field) => t('paySettings.loans.entity.quoted', { name: label(field) })).join(t('paySettings.people.separator'));

  useEffect(() => {
    onBusy(saving);
    return () => onBusy(false);
  }, [saving, onBusy]);

  useEffect(() => {
    const box = focusKey ? form.current?.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusKey)}"]`) : null;
    box?.querySelector<HTMLElement>('input, select')?.focus();
  }, [focusKey]);

  /** One change, saved at once. `stated` = all that the entity states with it; null = there is nothing it could be changed to any more. */
  function change({ fields, draft, stated, done }: Change) {
    setNotice(null);
    setFailure(null);
    if (draft) setDrafts((before) => ({ ...before, ...draft }));
    setWaiting((before) => before + 1);
    line.current = line.current.then(async () => {
      await send(fields, stated, done);
      // Something else may have been chosen since in the same field: that save is still to come.
      if (draft) setDrafts((before) => Object.fromEntries(Object.entries(before).filter(([field, value]) => draft[field as EntityField] !== value)));
      setWaiting((before) => before - 1);
    });
  }

  async function send(fields: readonly EntityField[], stated: Change['stated'], done: string) {
    for (let round = 1; ; round += 1) {
      const wanted = stated(latest.current);
      if (!wanted) return setNotice({ tone: 'warning', text: t('paySettings.loans.entity.stale') });
      const outcome = await saveEntityPolicy(client, entity.id, latest.current, wanted);
      if (outcome.kind === 'refused') return setFailure(outcome.failure);
      if (outcome.kind !== 'saved' && outcome.kind !== 'stale') return setNotice({ tone: 'warning', text: t(`paySettings.items.save.${outcome.kind}`) });
      latest.current = outcome.policy;
      onPolicy(outcome.policy);
      onSaved();
      if (outcome.kind === 'saved') return setNotice({ tone: 'success', text: done });
      // Somebody else was faster. In another value: this one is sent again with his. In this one: his stands.
      const theirs = outcome.changed.filter((field) => fields.includes(field));
      if (theirs.length > 0) return setNotice({ tone: 'warning', text: t('paySettings.items.save.stale', { names: names(theirs) }) });
      if (round === 3) return setNotice({ tone: 'warning', text: t('paySettings.loans.entity.stale') });
    }
  }

  const saved = t('paySettings.loans.entity.saved', { name });
  const choose = <Field extends EntityField>(field: Field, value: LoanScopePolicy[Field]) => {
    const draft = { [field]: value } as EntityDrafts;
    change({ fields: [field], draft, stated: (now) => statedWith(now, draft), done: saved });
  };
  /** The company's value becomes its own as it is. "No limit" cannot be stated by one legal entity. */
  const pin = (field: EntityField) => change({ fields: [field], stated: (now) => (now[field] === 0 ? null : statedWith(now, {}, [field])), done: saved });
  const reset = (fields: readonly EntityField[]) =>
    change({
      fields,
      stated: (now) => keepingOnly(now, ownFields(now).filter((field) => !fields.includes(field))),
      done: fields.length === own.length ? t('paySettings.loans.entity.resetDone', { name }) : t('paySettings.loans.entity.resetOne', { name, names: names(fields) }),
    });

  const origin =
    own.length === 0
      ? t('paySettings.loans.entity.follows', { name })
      : own.length === ENTITY_FIELDS.length
        ? t('paySettings.loans.entity.ownAll', { name })
        : t('paySettings.loans.entity.ownSome', { name, names: names(own) });

  if (!policy.may_change) {
    return (
      <>
        {heading(<p>{origin}</p>)}
        <p className="text-sm text-muted-foreground">{t('paySettings.loans.readOnly')}</p>
        <FactStrips
          facts={ENTITY_FIELDS.map((field) => ({
            label: label(field),
            value: field === 'one_active' ? formatSettingValue(ta, keyOf(field), !policy.one_active) : formatSettingValue(ta, keyOf(field), policy[field]),
          }))}
        />
      </>
    );
  }

  const turn = (words: string, onClick: () => void) => (
    <InfoMarkClose asChild>
      <Button type="button" variant="outline" size="sm" className="h-auto min-h-8 self-start whitespace-normal max-md:min-h-11" onClick={onClick}>
        {words}
      </Button>
    </InfoMarkClose>
  );
  /** Beside each value: whose it is, and the way to the other. */
  const markOf = (field: EntityField, more?: ReactNode) => {
    const inherited = isInherited(policy, field);
    return (
      <InfoMark label={t('paySettings.items.more.info', { name: label(field) })}>
        <p className="font-medium">{t(`paySettings.loans.entity.whose.${inherited ? 'company' : 'own'}`)}</p>
        {more}
        {inherited && policy[field] === 0 ? null : inherited ? turn(t('paySettings.loans.entity.pin'), () => pin(field)) : turn(t('paySettings.loans.entity.reset'), () => reset([field]))}
      </InfoMark>
    );
  };
  const wages = drafts.max_wage_multiple ?? policy.max_wage_multiple;
  const basis = drafts.wage_basis ?? policy.wage_basis;
  const select = (field: 'max_wage_multiple' | 'wage_basis', value: string | number, options: ReadonlyArray<string | number>, onChange: (value: string) => void, more?: ReactNode) => (
    <div data-setting={keyOf(field)}>
      <Field label={label(field)} mark={markOf(field, more)}>
        {(props) => (
          <Select {...props} name={keyOf(field)} value={String(value)} onChange={({ target }) => onChange(target.value)}>
            {options.map((option) => (
              <option key={option} value={option}>
                {wageOption(ta, keyOf(field), option)}
              </option>
            ))}
          </Select>
        )}
      </Field>
    </div>
  );
  return (
    <form ref={form} noValidate onSubmit={(event) => event.preventDefault()} className="flex flex-col gap-4">
      {heading(
        <>
          <p>{origin}</p>
          <p>{t('paySettings.loans.entity.types.about', { name })}</p>
          {own.length > 0 ? (
            <>
              <p>{t('paySettings.loans.entity.resetAbout', { name, names: names(own) })}</p>
              {turn(t('paySettings.loans.entity.reset'), () => reset(own))}
            </>
          ) : null}
        </>,
      )}
      <div className="grid gap-x-6 gap-y-4 md:grid-cols-2 xl:grid-cols-3">
        {select(
          'max_wage_multiple',
          wages,
          // "No limit" is the company's alone: it stands here only while this entity follows a company that has none.
          Array.from({ length: MOST_WAGES + 1 }, (_, count) => count).filter((count) => count > 0 || policy.max_wage_multiple === 0),
          (value) => choose('max_wage_multiple', Number(value)),
          policy.max_wage_multiple === 0 ? <p>{t('paySettings.loans.entity.noLimit')}</p> : null,
        )}
        {select('wage_basis', basis, CHOICES['loans.wage_basis']?.values ?? [], (value) => choose('wage_basis', value as LoanScopePolicy['wage_basis']), <p>{t(`paySettings.loans.wageAbout.${basis}`)}</p>)}
        <div data-setting={keyOf('one_active')} className="flex items-start gap-1 max-xl:md:col-span-2 xl:pt-8">
          <CheckboxField name={keyOf('one_active')} label={label('one_active')} checked={!(drafts.one_active ?? policy.one_active)} onChange={(several) => choose('one_active', !several)} />
          {markOf('one_active')}
        </div>
      </div>
      <div role="status" aria-live="polite" className="empty:hidden">
        {saving ? <InlineMessage>{ta('common.saving')}</InlineMessage> : notice ? <InlineMessage tone={notice.tone}>{notice.text}</InlineMessage> : null}
      </div>
      {failure && !saving ? <SaveFailureMessage failure={failure} /> : null}
    </form>
  );
}
