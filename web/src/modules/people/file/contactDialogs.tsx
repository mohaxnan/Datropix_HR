import { Field } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '../FormDialog';
import { NationalitySelect } from '../NationalitySelect';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type EmployeeContact, type EmployeeHome, fileApi } from './fileApi';
import { OptionalFields, TextField } from './fileFields';
import {
  NATIONAL_ADDRESS_FIELDS,
  contactValues,
  homeCountryValues,
  nationalAddressValues,
  toContact,
  toHomeCountry,
  toNationalAddress,
  validateContact,
  validateHomeCountry,
  validateNationalAddress,
  validatePersonalEmail,
} from './fileForms';
import { useRecordForm } from './useRecordForm';

interface DialogProps<T> {
  employeeId: string;
  onClose: () => void;
  onSaved: (saved: T) => void;
}

/** Work e-mail, phone and extension: everybody who may open the file sees them. */
export function ContactDialog({ employeeId, contact, onClose, onSaved }: DialogProps<EmployeeContact> & { contact: EmployeeContact }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const record = useRecordForm({
    initial: () => contactValues(contact),
    validate: validateContact,
    send: (values) => fileApi.putContact(client, employeeId, toContact(values)),
    onSaved,
  });
  return (
    <FormDialog title={t('file.contact.title')} description={t('file.contact.description')} onClose={onClose} {...record.form}>
      <TextField form={record} field="work_email" label={t('file.contact.email')} type="email" dir="ltr" placeholder="name@example.com" />
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <TextField form={record} field="work_phone" label={t('file.contact.phone')} type="tel" dir="ltr" />
        <TextField form={record} field="work_phone_extension" label={t('file.contact.extension')} inputMode="numeric" dir="ltr" />
      </div>
    </FormDialog>
  );
}

type HomeDialogProps = DialogProps<EmployeeHome> & { home: EmployeeHome };

export function PersonalEmailDialog({ employeeId, home, onClose, onSaved }: HomeDialogProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const record = useRecordForm({
    initial: () => ({ personal_email: home.personal_email ?? '' }),
    validate: validatePersonalEmail,
    send: (values) =>
      fileApi.putHome(client, employeeId, { ...home, personal_email: values.personal_email.trim().toLowerCase() || null }),
    onSaved,
  });
  return (
    <FormDialog title={t('file.home.email')} description={t('file.home.emailWhy')} onClose={onClose} {...record.form}>
      <TextField form={record} field="personal_email" label={t('file.home.email')} type="email" dir="ltr" placeholder="name@example.com" />
    </FormDialog>
  );
}

export function NationalAddressDialog({ employeeId, home, onClose, onSaved }: HomeDialogProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const record = useRecordForm({
    initial: () => nationalAddressValues(home.national_address),
    validate: validateNationalAddress,
    send: (values) => fileApi.putHome(client, employeeId, { ...home, national_address: toNationalAddress(values) }),
    onSaved,
  });
  const rest = NATIONAL_ADDRESS_FIELDS.filter((field) => field !== 'short_address');
  const filled = rest.some((field) => home.national_address?.[field]);
  const numeric = (field: string) => field === 'building_no' || field === 'postal_code' || field === 'additional_no';
  return (
    <FormDialog
      title={t('file.home.national')}
      description={t(home.national_address ? 'file.home.nationalEdit' : 'file.home.nationalAdd')}
      onClose={onClose}
      {...record.form}
    >
      <TextField
        form={record}
        field="short_address"
        label={t('file.home.field.short_address')}
        hint={t('file.home.shortHint')}
        dir="ltr"
        placeholder="ABCD1234"
      />
      <OptionalFields summary={t('file.home.parts')} open={filled || rest.some((field) => record.error(field))}>
        {rest.map((field) => (
          <TextField
            key={field}
            form={record}
            field={field}
            label={t(`file.home.field.${field}`)}
            {...(numeric(field) ? { dir: 'ltr', inputMode: 'numeric' as const } : {})}
          />
        ))}
      </OptionalFields>
    </FormDialog>
  );
}

export function HomeCountryDialog({ employeeId, home, onClose, onSaved }: HomeDialogProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const record = useRecordForm({
    initial: () => homeCountryValues(home.home_country_address),
    validate: validateHomeCountry,
    send: (values) => fileApi.putHome(client, employeeId, { ...home, home_country_address: toHomeCountry(values) }),
    onSaved,
  });
  return (
    <FormDialog
      title={t('file.home.abroad')}
      description={t(home.home_country_address ? 'file.home.abroadEdit' : 'file.home.abroadAdd')}
      onClose={onClose}
      {...record.form}
    >
      <Field label={t('file.home.field.country')} required error={record.error('country')}>
        {(control) => (
          <NationalitySelect
            {...control}
            name="country"
            value={record.values.country}
            onChange={(event) => record.set('country', event.target.value)}
          />
        )}
      </Field>
      <TextField form={record} field="address" label={t('file.home.field.address')} required />
      <TextField form={record} field="city" label={t('file.home.field.city')} />
    </FormDialog>
  );
}
