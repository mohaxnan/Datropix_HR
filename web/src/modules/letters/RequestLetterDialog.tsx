import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { lettersApi } from './lettersApi';
import {
  ADDRESSEE_MAX,
  type LetterFormErrors,
  type LetterFormValues,
  NEEDS_ADDRESSEE,
  NEEDS_PURPOSE,
  PURPOSE_MAX,
  emptyLetterForm,
  validateLetterRequest,
} from './lettersModel';
import { LETTER_LANGUAGES, LETTER_TYPES, type Letter, type LetterLanguage, type LetterType } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

const SERVER_FIELD: Record<string, keyof LetterFormValues> = {
  employee_id: 'employee_id',
  letter_type: 'letter_type',
  language: 'language',
  addressee: 'addressee',
  purpose: 'purpose',
};

/** Server detail codes (T-0123 `letters.rs`) → the message shown on the field. */
const SERVER_CODE: Record<string, string> = {
  REQUIRED: 'form.required',
  TOO_LONG: 'form.tooLong',
  INACTIVE: 'request.error.inactive',
  NOT_LINKED: 'request.error.notLinked',
  NO_CONTRACT: 'request.error.noContract',
  TEMPLATE_INACTIVE: 'request.error.templateInactive',
};

/**
 * Request an HR letter: type, language, and — for an embassy letter (the country) or a salary
 * transfer letter (the bank) — to whom; a purpose (required for a NOC). `onBehalf` = HR files for an
 * employee. The request goes to approval at once; the PDF is made when it is approved.
 */
export function RequestLetterDialog({
  onBehalf,
  employee,
  onClose,
  onCreated,
}: {
  onBehalf: boolean;
  /** Chosen before the dialog opened: the request is for him, shown by name and not changed here. */
  employee?: DirectoryEmployee;
  onClose: () => void;
  onCreated: (letter: Letter) => void;
}) {
  const { t, i18n } = useLettersTranslation();
  const client = useApiClient();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const pick = usePick();
  const employeeName = employee ? pick(employee.full_name_ar, employee.full_name_en) : '';
  const [values, setValues] = useState<LetterFormValues>(() => ({
    ...emptyLetterForm(i18n.language === 'en' ? 'EN' : 'AR'),
    employee_id: employee?.id ?? '',
  }));
  const [errors, setErrors] = useState<LetterFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = <K extends keyof LetterFormValues>(key: K, value: LetterFormValues[K]) =>
    setValues((current) => ({ ...current, [key]: value }));
  const needsAddressee = NEEDS_ADDRESSEE.has(values.letter_type);
  const needsPurpose = NEEDS_PURPOSE.has(values.letter_type);

  async function submit() {
    const { errors: next, body } = validateLetterRequest(values, { onBehalf });
    setErrors(next);
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => lettersApi.request(client, body));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const fields: LetterFormErrors = {};
    for (const detail of outcome.failure.details) {
      const key = SERVER_FIELD[detail.field];
      // "not linked" / "inactive" name the employee: on your own request there is no employee field.
      const target = key === 'employee_id' && !onBehalf ? 'letter_type' : key;
      if (target) fields[target] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const err = (key: keyof LetterFormValues) => (errors[key] ? t(errors[key]!, { max: key === 'addressee' ? ADDRESSEE_MAX : PURPOSE_MAX }) : undefined);

  return (
    <FormDialog
      title={employee ? t('request.titleForName', { name: employeeName }) : onBehalf ? t('request.titleFor') : t('request.title')}
      description={t('request.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('request.submit')}
    >
      {onBehalf ? (
        <Field label={t('request.employee')} required error={err('employee_id')}>
          {(control) =>
            employee ? (
              <Input {...control} name="employee" readOnly className="bg-muted" value={`${employeeName} · ${employee.employee_code}`} />
            ) : (
              <EmployeeSelect
                control={control}
                employees={directory.list}
                value={values.employee_id}
                onChange={(id) => set('employee_id', id)}
                placeholder={t('request.pickEmployee')}
              />
            )
          }
        </Field>
      ) : null}
      <Field label={t('request.type')} hint={t(`typeHint.${values.letter_type}`)} required error={err('letter_type')}>
        {(control) => (
          <Select
            {...control}
            name="letter_type"
            value={values.letter_type}
            onChange={(event) => set('letter_type', event.target.value as LetterType)}
          >
            {LETTER_TYPES.map((type) => (
              <option key={type} value={type}>
                {t(`type.${type}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('request.language')} hint={t('request.languageHint')} required error={err('language')}>
        {(control) => (
          <Select
            {...control}
            name="language"
            value={values.language}
            onChange={(event) => set('language', event.target.value as LetterLanguage)}
          >
            {LETTER_LANGUAGES.map((language) => (
              <option key={language} value={language}>
                {t(`language.${language}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {needsAddressee ? (
        <Field
          label={t(`request.addressee.${values.letter_type}`)}
          hint={t(`request.addresseeHint.${values.letter_type}`)}
          required
          error={err('addressee')}
        >
          {(control) => (
            <Input
              {...control}
              name="addressee"
              maxLength={ADDRESSEE_MAX}
              value={values.addressee}
              onChange={(event) => set('addressee', event.target.value)}
            />
          )}
        </Field>
      ) : null}
      <Field
        label={needsPurpose ? t('request.purposeRequired') : t('request.purpose')}
        hint={t('request.purposeHint', { max: PURPOSE_MAX })}
        required={needsPurpose}
        error={err('purpose')}
      >
        {(control) => (
          <Input {...control} name="purpose" maxLength={PURPOSE_MAX} value={values.purpose} onChange={(event) => set('purpose', event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}
