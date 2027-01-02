import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states/ApiFailureState';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import type { LoanType } from '@/modules/loans/loanTypes';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { nameProblem } from '../../entryName';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard, SettingsHead } from '../SettingsHead';
import { LeaveQuestion } from './LeaveQuestion';
import { REFUSED } from './LoanTypeDialogs';
import { WaysFields } from './WaysFields';
import { cleanName } from './itemChanges';
import { useItemName } from './itemName';
import { useSettingsGroup } from '../settingsGroup';
import { LOANS_HREF } from './itemPaths';
import { useTrouble } from './itemTrouble';
import { PAYOUT_WAYS, type ReadTypes, type TypeField, type TypeOutcome, type TypeValues, addType, changeType, differences, pickFields, typeValues } from './loanTypeChanges';

/** Contract `LoanTypeInput`. */
const MAX_NAME = 100;
const MAX_DESCRIPTION = 500;
const FORM_ID = 'loan-type-form';

interface Props {
  type: LoanType | null;
  /** The types of the list. */
  types: readonly LoanType[];
  /** A legal entity may have its own setting for the type. */
  perEntity?: boolean;
  read: ReadTypes;
  /** What the list says after the end; the page goes back to it by itself. */
  onSaved: (type: LoanType) => void;
  /** The type is not there any more. */
  onGone: () => void;
}

const NEW: TypeValues = { name_ar: '', name_en: '', description: '', payout_ways: ['IN_RUN'], default_payout: 'IN_RUN' };
type Errors = Partial<Record<TypeField, string>>;
const NAME_ERRORS: Record<string, string> = { NAME_TAKEN: 'paySettings.loans.types.taken', REQUIRED: 'paySettings.items.required', TOO_LONG: 'form.tooLong', INVALID_VALUE: 'entries.error.nameSymbols' };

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

/** The page of a new type (`type` = null) and of one that is there; it stands in the place of the list. */
export function LoanTypePage({ type: opened, types, perEntity = false, read, ...ends }: Props) {
  const { t } = usePayrollTranslation();
  const home = useSettingsGroup().keep(LOANS_HREF);
  const client = useApiClient();
  const nameOf = useItemName();
  /** The state the change starts from: read again when somebody else was faster. */
  const [type, setType] = useState(opened);
  const [known] = useState(() => new Set(types.map(({ id }) => id)));
  const [values, setValues] = useState(() => (opened ? typeValues(opened) : NEW));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);
  /** The list opens a moment after the end; a second press in between is not another save. */
  const ended = useRef(false);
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

  async function save(): Promise<boolean> {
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
        leave();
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
    if (outcome.kind === 'saved') end(() => ends.onSaved(outcome.item));
    else if (outcome.kind === 'gone') end(ends.onGone);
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

  const unsaved = differences(type ? typeValues(type) : NEW, values).length > 0;
  const guard = useLeaveGuard(unsaved || saving, home);
  function leave() {
    ended.current = true;
    guard.goTo(home);
  }
  function end(say: () => void) {
    say();
    // He may have got away all the same: then he is not fetched back.
    if (formRef.current) leave();
  }

  // Opened from the list, whose button is gone now.
  useEffect(() => {
    formRef.current?.focus({ preventScroll: true });
    document.documentElement.scrollTop = 0;
  }, []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || ended.current) return;
    const invalid = await save();
    // The errors render first.
    requestAnimationFrame(() => {
      const box = formRef.current;
      if (invalid) box?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      else box?.querySelector('[role="alert"]')?.scrollIntoView?.({ block: 'center' });
    });
  }

  const error = (field: TypeField) => (errors[field] ? t(errors[field]) : undefined);
  const nameField = (field: 'name_en' | 'name_ar', language: 'en' | 'ar') => (
    <Field label={t(language === 'en' ? 'paySettings.items.form.nameEn' : 'paySettings.items.form.nameAr')} required error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          lang={language}
          dir={language === 'ar' ? 'rtl' : 'ltr'}
          placeholder={t(`paySettings.loans.types.nameHint.${language}`)}
          disabled={saving}
          value={values[field]}
          onChange={({ target }) => change({ [field]: target.value }, field)}
        />
      )}
    </Field>
  );
  const title = type ? t('paySettings.items.form.editNamed', { name: nameOf(type) }) : t('paySettings.loans.types.add');

  return (
    <>
      <SettingsHead
        title={title}
        above={{ title: t('paySettings.menu.components'), href: home }}
        pinned
        actions={
          <>
            <Button type="submit" form={FORM_ID} disabled={saving} className="max-md:h-11">
              {saving ? t('paySettings.items.form.saving') : t(type ? 'paySettings.items.form.saveChanges' : 'paySettings.items.form.send')}
            </Button>
            <Button type="button" variant="outline" disabled={saving} className="max-md:h-11" onClick={leave}>
              {t('paySettings.items.form.cancel')}
            </Button>
          </>
        }
      />
      <LeaveQuestion guard={guard} text={t('paySettings.loans.types.leave')} wait={saving ? t('paySettings.loans.types.stillSaving') : undefined} />
      <Link href={home} className="mb-4 inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
        {t('paySettings.loans.types.back')}
      </Link>
      <form ref={formRef} id={FORM_ID} noValidate tabIndex={-1} aria-label={title} onSubmit={(event) => void submit(event)} className="mx-auto flex max-w-175 flex-col gap-6 outline-none max-md:pb-20">
        {Object.values(errors).some(Boolean) ? (
          <InlineMessage tone="danger" role="alert">
            {t('paySettings.items.form.summary')}
          </InlineMessage>
        ) : trouble.failure ? (
          <SaveFailureMessage failure={trouble.failure} />
        ) : null}
        {trouble.message}
        <SettingsCard id="loan-type-details" title={t('paySettings.loans.types.details')}>
          <div className="grid items-start gap-4 sm:grid-cols-2">
            {nameField('name_en', 'en')}
            {nameField('name_ar', 'ar')}
          </div>
          <Field label={t('paySettings.items.form.field.description')} error={error('description')}>
            {(control) => (
              <textarea
                {...control}
                name="description"
                rows={3}
                dir="auto"
                disabled={saving}
                className={cn(controlClasses, 'h-auto py-2')}
                value={values.description}
                onChange={({ target }) => change({ description: target.value }, 'description')}
              />
            )}
          </Field>
          {type ? <p className="text-sm text-muted-foreground">{t('paySettings.loans.types.renameEffect')}</p> : null}
        </SettingsCard>
        <SettingsCard id="loan-type-payout" title={t('paySettings.loans.types.payout.title')} about={t('paySettings.loans.types.payout.question')}>
          <WaysFields
            offered={PAYOUT_WAYS}
            value={{ ways: values.payout_ways, default: values.default_payout }}
            text={{
              title: t('paySettings.items.pay.ways'),
              note: t('paySettings.loans.types.payout.note'),
              name: (way) => t(`paySettings.loans.types.payout.way.${way}`),
              about: (way) => t(`paySettings.loans.types.payout.about.${way}`),
            }}
            error={error('payout')}
            disabled={saving}
            onChange={(next) => change({ payout_ways: [...next.ways], default_payout: next.default }, 'payout')}
          />
        </SettingsCard>
        {type ? null : <p className="text-sm text-muted-foreground">{t('paySettings.loans.types.next')}</p>}
        {type && perEntity ? <p className="text-sm text-muted-foreground">{t('paySettings.loans.entity.types.companyKeeps')}</p> : null}
      </form>
    </>
  );
}
