import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { loansApi } from '@/modules/loans/loansApi';
import type { LoanPolicyEntity, LoanScopePolicy } from '@/modules/loans/loanTypes';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import { CHOICES, i18nKeyOf } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { FactStrips } from '../SettingsHead';
import { ENTITY_FIELDS, type EntityDrafts, type EntityField, changedFields, isInherited, keepingOnly, ownFields, saveEntityPolicy, statedWith } from './entityPolicy';
import { useItemName } from './itemName';
import { useTrouble } from './itemTrouble';
import { LOAN_FIELDS } from './loanPolicy';

const MOST_WAGES = LOAN_FIELDS[0].max;
const keyOf = (field: EntityField) => `loans.${field}`;
type Notice = { tone: 'success' | 'warning'; text: string };

interface Props {
  entity: LoanPolicyEntity;
  /** Something is chosen here that is not saved. */
  onTyped: (typed: boolean) => void;
  /** A save is under way. */
  onBusy: (busy: boolean) => void;
  /** What the entity states has changed. */
  onSaved: () => void;
}

/** The loan rules one legal entity can have of its own, and which of them are the company's (T-0280 S4c). */
export function EntityPolicyForm(props: Props) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => loansApi.policyOfEntity(client, props.entity.id), [client, props.entity.id]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  return <Form {...props} policy={state.data} onPolicy={setData} />;
}

function Form({ entity, policy, onPolicy, onTyped, onBusy, onSaved }: Props & { policy: LoanScopePolicy; onPolicy: (policy: LoanScopePolicy) => void }) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const form = useRef<HTMLFormElement>(null);
  const noticeRef = useRef<HTMLDivElement>(null);
  const [drafts, setDrafts] = useState<EntityDrafts>({});
  const [pinned, setPinned] = useState<readonly EntityField[]>([]);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  /** The values that are to go back to the company's. */
  const [resetting, setResetting] = useState<readonly EntityField[] | null>(null);

  const name = nameOf(entity);
  const own = ownFields(policy);
  const changed = changedFields(policy, drafts, pinned);
  const dirty = changed.length > 0;
  const label = (field: EntityField) =>
    field === 'wage_basis' ? t('paySettings.loans.wageBasis') : field === 'one_active' ? t('paySettings.loans.several') : ta(`settings.key.${i18nKeyOf(keyOf(field))}.label`);
  const names = (fields: readonly EntityField[]) => fields.map((field) => t('paySettings.loans.entity.quoted', { name: label(field) })).join(t('paySettings.people.separator'));

  useEffect(() => {
    onTyped(dirty);
    return () => onTyped(false);
  }, [dirty, onTyped]);

  useEffect(() => {
    onBusy(saving);
    return () => onBusy(false);
  }, [saving, onBusy]);

  useEffect(() => {
    const box = focusKey ? form.current?.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusKey)}"]`) : null;
    box?.querySelector<HTMLElement>('input, select')?.focus();
  }, [focusKey]);

  function choose(next: EntityDrafts) {
    setNotice(null);
    setFailure(null);
    setDrafts((now) => ({ ...now, ...next }));
  }

  function pin(field: EntityField, to: boolean) {
    setNotice(null);
    setFailure(null);
    setPinned((now) => [...now.filter((one) => one !== field), ...(to ? [field] : [])]);
  }

  function drop(fields: readonly EntityField[]) {
    setDrafts((before) => Object.fromEntries(Object.entries(before).filter(([field]) => !fields.includes(field as EntityField))));
    setPinned((before) => before.filter((field) => !fields.includes(field)));
  }

  /** Somebody else was faster: his values are shown, and what was chosen in the others stays. */
  function rebase(now: LoanScopePolicy, theirs: readonly EntityField[]) {
    onPolicy(now);
    drop(theirs);
    // "No limit" cannot be stated for a legal entity: the company has it now, so there is no value to make its own.
    if (now.max_wage_multiple === 0) setPinned((before) => before.filter((field) => field !== 'max_wage_multiple'));
    setNotice({ tone: 'warning', text: theirs.length > 0 ? t('paySettings.items.save.stale', { names: names(theirs) }) : t('paySettings.loans.entity.stale') });
    onSaved();
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving || !dirty) return;
    setNotice(null);
    setFailure(null);
    setSaving(true);
    const outcome = await saveEntityPolicy(client, entity.id, policy, statedWith(policy, drafts, pinned));
    setSaving(false);
    if (outcome.kind === 'saved') {
      onPolicy(outcome.policy);
      drop(ENTITY_FIELDS);
      setNotice({ tone: 'success', text: t('paySettings.loans.entity.saved', { name }) });
      onSaved();
    } else if (outcome.kind === 'stale') rebase(outcome.policy, outcome.changed);
    else if (outcome.kind === 'refused') setFailure(outcome.failure);
    else setNotice({ tone: 'warning', text: t(`paySettings.items.save.${outcome.kind}`) });
  }

  const origin =
    own.length === 0
      ? t('paySettings.loans.entity.follows', { name })
      : own.length === ENTITY_FIELDS.length
        ? t('paySettings.loans.entity.ownAll', { name })
        : t('paySettings.loans.entity.ownSome', { name, names: names(own) });

  if (!policy.may_change) {
    return (
      <>
        <InlineMessage>{origin}</InlineMessage>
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

  /** Under each value: whose it is. */
  const whose = (field: EntityField) => t(`paySettings.loans.entity.whose.${changed.includes(field) ? 'changed' : isInherited(policy, field) ? 'company' : 'own'}`);
  /** The company's value is made its own as it is, or its own is given up for the company's. */
  const turn = (field: EntityField) => {
    const inherited = isInherited(policy, field);
    // "No limit" cannot be stated by one legal entity.
    if (changed.includes(field) || (inherited && policy[field] === 0)) return null;
    const words = t(inherited ? 'paySettings.loans.entity.pin' : 'paySettings.loans.entity.reset');
    return (
      <Button type="button" variant="link" size="sm" className="self-start px-0 underline max-md:h-11" disabled={saving} onClick={() => (inherited ? pin(field, true) : setResetting([field]))}>
        {words}
        <span className="sr-only">: {label(field)}</span>
      </Button>
    );
  };
  const wages = drafts.max_wage_multiple ?? policy.max_wage_multiple;
  const basis = drafts.wage_basis ?? policy.wage_basis;
  const select = (field: 'max_wage_multiple' | 'wage_basis', value: string | number, options: ReadonlyArray<string | number>, onChange: (value: string) => void, more?: ReactNode) => (
    <div data-setting={keyOf(field)} className="flex flex-col gap-1">
      <Field
        label={label(field)}
        hint={
          <>
            <span className="block font-medium">{whose(field)}</span>
            {more}
          </>
        }
      >
        {(props) => (
          <Select {...props} name={keyOf(field)} value={String(value)} disabled={saving} onChange={({ target }) => onChange(target.value)}>
            {options.map((option) => (
              <option key={option} value={option}>
                {formatSettingValue(ta, keyOf(field), option)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {turn(field)}
    </div>
  );
  return (
    <form ref={form} noValidate onSubmit={(event) => void save(event)} className="flex flex-col gap-4">
      <InlineMessage>{origin}</InlineMessage>
      <div className="grid gap-x-6 gap-y-4 md:grid-cols-2 xl:grid-cols-3">
        {select(
          'max_wage_multiple',
          wages,
          // "No limit" is the company's alone: it stands here only while this entity follows a company that has none.
          Array.from({ length: MOST_WAGES + 1 }, (_, count) => count).filter((count) => count > 0 || policy.max_wage_multiple === 0),
          (value) => choose({ max_wage_multiple: Number(value) }),
          policy.max_wage_multiple === 0 ? <span className="block">{t('paySettings.loans.entity.noLimit')}</span> : null,
        )}
        {select(
          'wage_basis',
          basis,
          CHOICES['loans.wage_basis']?.values ?? [],
          (value) => choose({ wage_basis: value as LoanScopePolicy['wage_basis'] }),
          <span className="block">{t(`paySettings.loans.wageAbout.${basis}`)}</span>,
        )}
        <div data-setting={keyOf('one_active')} className="flex flex-col gap-1 max-xl:md:col-span-2 xl:pt-8">
          <CheckboxField
            name={keyOf('one_active')}
            label={label('one_active')}
            checked={!(drafts.one_active ?? policy.one_active)}
            disabled={saving}
            onChange={(several) => choose({ one_active: !several })}
          />
          <p className="ps-6 text-xs font-medium text-muted-foreground">{whose('one_active')}</p>
          <div className="ps-6">{turn('one_active')}</div>
        </div>
      </div>
      <div ref={noticeRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {notice ? <InlineMessage tone={notice.tone}>{notice.text}</InlineMessage> : null}
      </div>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" className="max-md:h-11" disabled={!dirty || saving}>
          {saving ? ta('common.saving') : t('paySettings.loans.save')}
        </Button>
        {dirty && !saving ? (
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11"
            onClick={() => {
              drop(ENTITY_FIELDS);
              setFailure(null);
              setNotice(null);
            }}
          >
            {t('paySettings.cancel')}
          </Button>
        ) : null}
        {own.length > 0 && !dirty && !saving ? (
          <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setResetting(own)}>
            {t('paySettings.loans.entity.reset')}
          </Button>
        ) : null}
      </div>
      {resetting ? (
        <ResetPolicyDialog
          entity={entity}
          policy={policy}
          keeping={own.filter((field) => !resetting.includes(field))}
          names={names(resetting)}
          onClose={() => setResetting(null)}
          onSaved={(after) => {
            setResetting(null);
            onPolicy(after);
            drop(resetting);
            setNotice({ tone: 'success', text: resetting.length === own.length ? t('paySettings.loans.entity.resetDone', { name }) : t('paySettings.loans.entity.resetOne', { name, names: names(resetting) }) });
            onSaved();
            // The button that opened the question is gone.
            requestAnimationFrame(() => noticeRef.current?.focus());
          }}
          onStale={(now, theirs) => {
            setResetting(null);
            rebase(now, theirs);
          }}
        />
      ) : null}
    </form>
  );
}

/** Asked before the entity gives up values of its own. */
function ResetPolicyDialog({
  entity,
  policy,
  keeping,
  names,
  onClose,
  onSaved,
  onStale,
}: {
  entity: LoanPolicyEntity;
  policy: LoanScopePolicy;
  /** Those that stay its own. */
  keeping: readonly EntityField[];
  names: string;
  onClose: () => void;
  onSaved: (policy: LoanScopePolicy) => void;
  onStale: (policy: LoanScopePolicy, changed: EntityField[]) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const name = useItemName()(entity);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble({});

  async function submit() {
    trouble.clear();
    setSaving(true);
    const outcome = await saveEntityPolicy(client, entity.id, policy, keepingOnly(policy, keeping));
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.policy);
    else if (outcome.kind === 'stale') onStale(outcome.policy, outcome.changed);
    else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else trouble.lost(outcome.kind);
    return false;
  }

  return (
    <FormDialog title={t('paySettings.loans.entity.reset')} saving={saving} failure={trouble.failure} hasErrors={false} onClose={onClose} onSubmit={submit} submitLabel={t('paySettings.loans.entity.resetAction')}>
      <p className="text-sm">{t('paySettings.loans.entity.resetAbout', { name, names })}</p>
      <p className="text-sm text-muted-foreground">{t('paySettings.loans.keeps')}</p>
      {trouble.message}
    </FormDialog>
  );
}
