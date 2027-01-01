import { useState } from 'react';
import { Field, InlineMessage, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import type { LoanPayoutWay, LoanType } from '@/modules/loans/loanTypes';
import type { SettingView } from '@/modules/settings/settingsModel';
import { nameProblem } from '../../entryName';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { WaysFields } from './WaysFields';
import { saveSettings } from './companySettings';
import { cleanName } from './itemChanges';
import { useItemName } from './itemName';
import { Alert, useTrouble } from './itemTrouble';
import { ADVANCE_KEY } from './loanPolicy';
import { PAYOUT_WAYS, type ReadTypes, type TypeField, type TypeOutcome, type TypeValues, addType, changeType, differences, pickFields, removeType, typeValues } from './loanTypeChanges';

// The questions and forms of a type of loan (T-0279 S4): add, edit, on / off, delete; built as those of the pay items.

/** Contract `LoanTypeInput`. */
const MAX_NAME = 100;
const MAX_DESCRIPTION = 500;

/** What the server refuses for the type as a whole, each in its own words. */
const REFUSED: Record<string, string> = {
  TYPE_USED: 'paySettings.loans.types.refused.used',
  READY_TYPE: 'paySettings.loans.types.refused.ready',
  STALE_VERSION: 'paySettings.loans.types.refused.stale',
};

interface DialogProps {
  type: LoanType;
  read: ReadTypes;
  onClose: () => void;
  onSaved: (type: LoanType) => void;
  /** The type is not there any more. */
  onGone: () => void;
}

const NEW: TypeValues = { name_ar: '', name_en: '', description: '', payout_ways: ['IN_RUN'], default_payout: 'IN_RUN' };
type Errors = Partial<Record<TypeField, string>>;
const NAME_ERRORS: Record<string, string> = { NAME_TAKEN: 'paySettings.loans.types.taken', REQUIRED: 'form.required', TOO_LONG: 'form.tooLong', INVALID_VALUE: 'entries.error.nameSymbols' };

/** The answer of the server at its field; codes of no field are left out. */
function serverErrors(failure: ApiFailure): Errors {
  const found: Errors = {};
  for (const { field, code } of failure.details) {
    if ((field === 'name_ar' || field === 'name_en') && NAME_ERRORS[code]) found[field] = NAME_ERRORS[code];
    else if (field === 'description') found.description = code === 'TOO_LONG' ? 'paySettings.items.form.descriptionLong' : 'form.invalid';
    else if (field === 'payout_ways') found.payout = 'paySettings.loans.types.payout.missing';
    else if (field === 'default_payout') found.payout = 'paySettings.loans.types.payout.notAllowed';
  }
  return found;
}

/** The form of a new type (`type` = null) and of one that is there. */
export function LoanTypeFormDialog({ type: opened, types, perEntity = false, read, onClose, onSaved, onGone }: Omit<DialogProps, 'type'> & { type: LoanType | null; /** The types on the screen. */ types: readonly LoanType[]; perEntity?: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  /** The state the change starts from: read again when somebody else was faster. */
  const [type, setType] = useState(opened);
  const [known] = useState(() => new Set(types.map(({ id }) => id)));
  const [values, setValues] = useState(() => (opened ? typeValues(opened) : NEW));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  const trouble = useTrouble(REFUSED);
  const fieldNames = (fields: readonly TypeField[]) =>
    fields.map((field) => t(field === 'payout' ? 'paySettings.loans.types.payout.title' : `paySettings.items.form.field.${field}`)).join(t('paySettings.items.form.and'));

  function change(next: Partial<TypeValues>, field: TypeField) {
    setValues((before) => ({ ...before, ...next }));
    setErrors((before) => ({ ...before, [field]: undefined }));
  }

  function check(typed: TypeValues): Errors {
    const found: Errors = {};
    for (const field of ['name_en', 'name_ar'] as const) {
      const problem = nameProblem(typed[field], MAX_NAME);
      if (problem) found[field] = problem;
    }
    if ([...typed.description].length > MAX_DESCRIPTION) found.description = 'paySettings.items.form.descriptionLong';
    return found;
  }

  /** Somebody else was faster: his values are shown, and what was typed in the others stays. */
  function rebase(now: LoanType) {
    const after = typeValues(now);
    const changed = differences(type ? typeValues(type) : NEW, after);
    setValues((typed) => ({ ...typed, ...pickFields(after, changed) }));
    setType(now);
    trouble.setNotice(changed.length > 0 ? t('paySettings.items.save.stale', { names: fieldNames(changed) }) : t('paySettings.loans.types.refused.stale'));
  }

  async function submit() {
    const typed = { ...values, name_ar: cleanName(values.name_ar), name_en: cleanName(values.name_en), description: values.description.trim() };
    const found = check(typed);
    setErrors(found);
    trouble.clear();
    if (Object.keys(found).length > 0) return true;
    let outcome: TypeOutcome;
    if (type) {
      // Only what changed is sent.
      const changed = differences(typeValues(type), typed);
      if (changed.length === 0) {
        onClose();
        return false;
      }
      setSaving(true);
      outcome = await changeType(client, type, pickFields(typed, changed), read);
    } else {
      setSaving(true);
      outcome = await addType(client, typed, known, doubt, read);
      setDoubt(doubt || outcome.kind === 'notSaved' || outcome.kind === 'unknown');
    }
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.item);
    else if (outcome.kind === 'gone') onGone();
    else if (outcome.kind === 'stale') rebase(outcome.item);
    else if (outcome.kind === 'differs') {
      // A try without an answer did add it: from here on the form changes that type, and what is typed stays.
      setType(outcome.item);
      trouble.setNotice(t('paySettings.items.form.differs', { name: nameOf(outcome.item), fields: fieldNames(differences(typeValues(outcome.item), typed)) }));
    } else if (outcome.kind !== 'refused') trouble.lost(outcome.kind);
    else {
      const atFields = serverErrors(outcome.failure);
      setErrors(atFields);
      if (Object.keys(atFields).length > 0) return true;
      trouble.setFailure(outcome.failure);
    }
    return false;
  }

  const error = (field: TypeField) => (errors[field] ? t(errors[field]) : undefined);
  const nameField = (field: 'name_en' | 'name_ar', language: 'en' | 'ar') => (
    <Field label={t(`paySettings.items.form.field.${field}`)} hint={<bdi>{t(`paySettings.loans.types.nameHint.${language}`)}</bdi>} required error={error(field)}>
      {(control) => <Input {...control} name={field} lang={language} dir={language === 'ar' ? 'rtl' : 'ltr'} value={values[field]} onChange={({ target }) => change({ [field]: target.value }, field)} />}
    </Field>
  );

  return (
    <FormDialog
      title={type ? t('paySettings.items.form.edit', { name: nameOf(type) }) : t('paySettings.loans.types.formAdd')}
      saving={saving}
      failure={trouble.failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(type ? 'paySettings.items.form.save' : 'paySettings.items.form.addAction')}
      stickyActions
    >
      {trouble.message}
      {nameField('name_en', 'en')}
      {nameField('name_ar', 'ar')}
      <Field label={t('paySettings.items.form.description')} error={error('description')}>
        {(control) => <textarea {...control} name="description" rows={3} dir="auto" className={cn(controlClasses, 'h-auto py-2')} value={values.description} onChange={({ target }) => change({ description: target.value }, 'description')} />}
      </Field>
      <WaysFields
        offered={PAYOUT_WAYS}
        value={{ ways: values.payout_ways, default: values.default_payout }}
        text={{
          title: t('paySettings.loans.types.payout.title'),
          question: t('paySettings.loans.types.payout.question'),
          note: t('paySettings.loans.types.payout.note'),
          name: (way) => t(`paySettings.loans.types.payout.way.${way}`),
          about: (way) => t(`paySettings.loans.types.payout.about.${way}`),
        }}
        error={error('payout')}
        onChange={(next) => change({ payout_ways: [...next.ways], default_payout: next.default }, 'payout')}
      />
      <p className="text-sm text-muted-foreground">{t(type ? 'paySettings.loans.types.renameEffect' : 'paySettings.loans.types.next')}</p>
      {type && perEntity ? <p className="text-sm text-muted-foreground">{t('paySettings.loans.entity.types.companyKeeps')}</p> : null}
    </FormDialog>
  );
}

/**
 * Off or on, asked first. A type that follows the rule of an advance is also held back by a setting of the policy: turning it
 * on turns that on too, and the question names the other types that come back with it.
 */
export function LoanTypeSwitchDialog({
  type: opened,
  stop,
  types,
  perEntity,
  settings,
  onSettings,
  read,
  onClose,
  onSaved,
  onGone,
}: DialogProps & { stop: boolean; types: readonly LoanType[]; /** A legal entity may have its own setting for the type. */ perEntity: boolean; settings: readonly SettingView[]; onSettings: (settings: SettingView[]) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [type, setType] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(REFUSED);
  const name = nameOf(type);
  /** The type itself was turned on here, and the setting of the company was not yet. */
  const [half, setHalf] = useState(false);
  /** The policy stands in the way: a type that is not stopped says so itself, for one that is stopped the setting is asked. */
  const isHeldBack = (one: LoanType) => one.kind === 'ADVANCE' && (one.stopped_at === null ? !one.offered : settings.find(({ key }) => key === ADVANCE_KEY)?.value !== true);
  const heldBack = !stop && isHeldBack(type);
  const others = types.filter(({ id }) => id !== type.id);
  const alsoOn = heldBack ? others.filter((other) => other.kind === 'ADVANCE' && other.stopped_at === null) : [];

  /** The policy lets advances be asked for again. Only an answer that says so counts; anything else is said. */
  async function release(now: LoanType, turnedOn: boolean): Promise<void> {
    // The setting on the page may be older than the type: it is off now, and that is what he was asked about.
    const seen = settings.map((setting) => (setting.key === ADVANCE_KEY ? { ...setting, value: false } : setting));
    const outcome = await saveSettings(client, seen, [{ key: ADVANCE_KEY, value: true }]);
    if (outcome.kind !== 'failed' && outcome.settings) onSettings(outcome.settings);
    const list = await read();
    const fresh = list?.find(({ id }) => id === now.id);
    if (list && !fresh) return onGone();
    if (fresh?.offered) return onSaved(fresh);
    if (fresh) setType(fresh);
    if (outcome.kind === 'saved') {
      if (!fresh) return onSaved({ ...now, offered: true });
      return trouble.setNotice(t('paySettings.loans.types.refused.stale'));
    }
    const lost = outcome.kind === 'unknown' && !outcome.settings ? 'unknown' : 'notSaved';
    if (turnedOn) {
      trouble.setNotice(t(`paySettings.loans.types.half.${lost}`, { name }));
      // Trying again does not help him then; the other reasons would say that nothing was changed.
      if (outcome.kind === 'failed' && ['denied', 'unauthenticated'].includes(outcome.failure.kind)) trouble.setFailure(outcome.failure);
    } else if (outcome.kind === 'failed') trouble.setFailure(outcome.failure);
    else trouble.lost(lost);
  }

  async function submit() {
    trouble.clear();
    setSaving(true);
    await save();
    setSaving(false);
    return false;
  }

  async function save(): Promise<void> {
    let now = type;
    let turnedOn = half;
    if (stop !== (type.stopped_at !== null)) {
      const outcome = await changeType(client, type, { stopped: stop }, read);
      if (outcome.kind === 'gone') return onGone();
      if (outcome.kind === 'refused') return trouble.setFailure(outcome.failure);
      if (outcome.kind === 'notSaved' || outcome.kind === 'unknown') return trouble.lost(outcome.kind);
      setType(outcome.item);
      if (outcome.kind !== 'saved') return trouble.setNotice(t('paySettings.loans.types.refused.stale'));
      now = outcome.item;
      turnedOn = !stop;
      setHalf(turnedOn);
    }
    if (stop || now.offered) return onSaved(now);
    // The question did not speak of the setting: it does now, and he is asked again.
    if (!heldBack) {
      void read();
      return trouble.setNotice(t('paySettings.loans.types.policyOff', { name }));
    }
    return release(now, turnedOn);
  }

  const effects = [
    t(stop ? 'paySettings.loans.turnOff' : 'paySettings.loans.turnOn'),
    ...(heldBack ? [t('paySettings.loans.types.policyToo')] : []),
    ...(perEntity ? [t('paySettings.loans.entity.types.companyKeeps')] : []),
    t('paySettings.loans.keeps'),
    ...(alsoOn.length > 0 ? [t('paySettings.loans.types.alsoOn', { names: alsoOn.map(nameOf).join(t('paySettings.items.form.and')) })] : []),
    ...(stop ? [t('paySettings.items.switch.again')] : []),
  ];

  return (
    <FormDialog
      title={t(stop ? 'paySettings.items.turn.off' : 'paySettings.items.turn.on', { name })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(stop ? 'paySettings.items.turn.offAction' : 'paySettings.items.turn.onAction')}
    >
      {stop && !others.some(({ offered }) => offered) ? <InlineMessage tone="warning">{t(perEntity ? 'paySettings.loans.entity.types.companyLast' : 'paySettings.loans.types.lastOne')}</InlineMessage> : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {trouble.message}
    </FormDialog>
  );
}

/** The question before a type goes for good. */
export function LoanTypeDeleteDialog({ type: opened, read, onClose, onSaved }: Omit<DialogProps, 'onGone'>) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [type, setType] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(REFUSED);
  const used = (type.loan_count ?? 0) > 0;

  async function submit() {
    trouble.clear();
    setSaving(true);
    const outcome = await removeType(client, type, read);
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(type);
    else if (outcome.kind === 'stale') {
      setType(outcome.item);
      if (!outcome.item.loan_count) trouble.setNotice(t('paySettings.loans.types.refused.stale'));
    } else if (outcome.kind === 'refused') {
      trouble.setFailure(outcome.failure);
      void read();
    } else if (outcome.kind === 'notSaved' || outcome.kind === 'unknown') trouble.lost(outcome.kind);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.items.delete.title', { name: nameOf(type) })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('paySettings.items.delete.action')}
      submitVariant="destructive"
      hideSubmit={used}
    >
      {used ? <Alert>{t('paySettings.loans.types.refused.used')}</Alert> : <p className="text-sm">{t('paySettings.loans.types.deleteAbout')}</p>}
      {trouble.message}
    </FormDialog>
  );
}
