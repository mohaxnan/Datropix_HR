import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type MouseEvent, type ReactNode, useRef, useState } from 'react';
import { Attachments } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import type { ClientResult } from '@/lib/apiResult';
import { type Calendar, switchCalendar } from '@/modules/people/documentForm';
import type { DependantInput, EmergencyContactInput, QualificationInput } from '@/modules/people/file/fileApi';
import { DependantDialog, EmergencyDialog, QualificationDialog } from '@/modules/people/file/recordDialogs';
import { NationalitySelect } from '@/modules/people/NationalitySelect';
import { Ltr, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { PAPER_OWNER_TYPE, type PrehireFormField, type PrehirePaper } from './prehireApi';
import { LIST_MAX, LTR_CODES, type ListCode, NATIONAL_ADDRESS_FIELDS, type SpaceErrors, type SpaceValues, type TextCode } from './prehireModel';

/** What every part of the person's form needs: his values, their problems, a way to change them. */
export interface SpaceForm {
  values: SpaceValues;
  errors: SpaceErrors;
  disabled: boolean;
  change: (next: (previous: SpaceValues) => SpaceValues, paths: readonly string[]) => void;
}

/** The problem of a field path in words, or undefined. */
function useErrorOf(form: SpaceForm) {
  const { t } = usePeopleTranslation();
  return (path: string) => {
    const key = form.errors[path];
    return key ? t(key) : undefined;
  };
}

/** The fields of the PERSONAL and BANK parts, one control each, in form order. */
export function ValueFields({ form, fields }: { form: SpaceForm; fields: readonly PrehireFormField[] }) {
  return (
    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
      {fields.map((field) =>
        field.code === 'birth_date' ? (
          <BirthDate key={field.code} form={form} required={field.required} />
        ) : (
          <ValueField key={field.code} form={form} code={field.code as TextCode} required={field.required} />
        ),
      )}
    </div>
  );
}

const INPUT: Partial<Record<TextCode, { type?: string; inputMode?: 'numeric' | 'email' | 'tel'; autoComplete?: string }>> = {
  national_id: { inputMode: 'numeric' },
  iqama_number: { inputMode: 'numeric' },
  mobile: { type: 'tel', autoComplete: 'tel' },
  personal_email: { inputMode: 'email', autoComplete: 'email' },
};

/** Fields with a line on how to write them. */
const HINTED: ReadonlySet<TextCode> = new Set<TextCode>(['national_id', 'iqama_number', 'passport_number', 'mobile', 'iban']);

function ValueField({ form, code, required }: { form: SpaceForm; code: TextCode; required: boolean }) {
  const { t } = usePeopleTranslation();
  const errorOf = useErrorOf(form);
  const value = form.values.text[code];
  const set = (next: string) => form.change((previous) => ({ ...previous, text: { ...previous.text, [code]: next } }), [code]);
  const label = t(`prehire.field.${code}`);
  const hint = HINTED.has(code) ? t(`prehire.fieldHint.${code}`) : undefined;
  return (
    <Field label={label} hint={hint} required={required} error={errorOf(code)}>
      {(control) =>
        code === 'nationality' ? (
          <NationalitySelect {...control} name={code} disabled={form.disabled} value={value} onChange={(event) => set(event.target.value)} />
        ) : code === 'gender' ? (
          <Select {...control} name={code} disabled={form.disabled} value={value} onChange={(event) => set(event.target.value)}>
            <option value="">{t('form.choose')}</option>
            <option value="MALE">{t('gender.MALE')}</option>
            <option value="FEMALE">{t('gender.FEMALE')}</option>
          </Select>
        ) : (
          <Input
            {...control}
            name={code}
            type={INPUT[code]?.type ?? 'text'}
            inputMode={INPUT[code]?.inputMode}
            autoComplete={INPUT[code]?.autoComplete ?? 'off'}
            dir={LTR_CODES.has(code) ? 'ltr' : undefined}
            disabled={form.disabled}
            value={value}
            onChange={(event) => set(event.target.value)}
          />
        )
      }
    </Field>
  );
}

/** The birth date as it stands on his document: Gregorian, or Hijri kept as written. */
function BirthDate({ form, required }: { form: SpaceForm; required: boolean }) {
  const { t } = usePeopleTranslation();
  const errorOf = useErrorOf(form);
  const { value, calendar } = form.values.birth;
  const hijri = calendar === 'HIJRI';
  const set = (birth: SpaceValues['birth']) => form.change((previous) => ({ ...previous, birth }), ['birth_date']);
  const changeCalendar = (to: Calendar) => {
    // The document form already converts a typed date between the calendars.
    const { issue_date } = switchCalendar({ document_type: 'OTHER', number: '', issue_place: '', expiry_date: '', issue_date: value, calendar }, to);
    set({ value: issue_date, calendar: to });
  };
  return (
    <>
      <Field label={t('prehire.field.birth_date')} hint={hijri ? t('docForm.hint.hijri') : undefined} required={required} error={errorOf('birth_date')}>
        {(control) => (
          <Input
            {...control}
            name="birth_date"
            type={hijri ? 'text' : 'date'}
            inputMode={hijri ? 'numeric' : undefined}
            placeholder={hijri ? '1420-09-23' : undefined}
            dir="ltr"
            disabled={form.disabled}
            value={value}
            onChange={(event) => set({ value: event.target.value, calendar })}
          />
        )}
      </Field>
      <Field label={t('prehire.space.birthCalendar')}>
        {(control) => (
          <Select {...control} name="birth_calendar" disabled={form.disabled} value={calendar} onChange={(event) => changeCalendar(event.target.value as Calendar)}>
            <option value="GREGORIAN">{t('docForm.calendar.GREGORIAN')}</option>
            <option value="HIJRI">{t('docForm.calendar.HIJRI')}</option>
          </Select>
        )}
      </Field>
    </>
  );
}

/** The ADDRESS part: the Saudi national address and the address in his home country, each as asked. */
export function AddressFields({ form, fields }: { form: SpaceForm; fields: readonly PrehireFormField[] }) {
  const { t } = usePeopleTranslation();
  const errorOf = useErrorOf(form);
  const national = fields.find((field) => field.code === 'national_address');
  const abroad = fields.find((field) => field.code === 'home_country_address');
  const setNational = (field: string, next: string) =>
    form.change((previous) => ({ ...previous, national_address: { ...previous.national_address, [field]: next } }), [`national_address.${field}`, 'national_address']);
  const setAbroad = (field: string, next: string) =>
    form.change((previous) => ({ ...previous, home_country_address: { ...previous.home_country_address, [field]: next } }), [
      `home_country_address.${field}`,
      'home_country_address',
    ]);
  const numeric = (field: string) => field === 'building_no' || field === 'postal_code' || field === 'additional_no';
  return (
    <div className="flex flex-col gap-6">
      {national ? (
        <Group title={t('prehire.field.national_address')} required={national.required} hint={t('prehire.space.nationalHint')} error={errorOf('national_address')}>
          {NATIONAL_ADDRESS_FIELDS.map((field) => (
            <Field
              key={field}
              label={t(`file.home.field.${field}`)}
              hint={field === 'short_address' ? t('file.home.shortHint') : undefined}
              error={errorOf(`national_address.${field}`)}
            >
              {(control) => (
                <Input
                  {...control}
                  name={`national_address.${field}`}
                  dir={numeric(field) || field === 'short_address' ? 'ltr' : undefined}
                  inputMode={numeric(field) ? 'numeric' : undefined}
                  autoComplete="off"
                  disabled={form.disabled}
                  value={form.values.national_address[field]}
                  onChange={(event) => setNational(field, event.target.value)}
                />
              )}
            </Field>
          ))}
        </Group>
      ) : null}
      {abroad ? (
        <Group title={t('prehire.field.home_country_address')} required={abroad.required} hint={t('prehire.space.abroadHint')} error={errorOf('home_country_address')}>
          <Field label={t('file.home.field.country')} error={errorOf('home_country_address.country')}>
            {(control) => (
              <NationalitySelect
                {...control}
                name="home_country_address.country"
                disabled={form.disabled}
                value={form.values.home_country_address.country}
                onChange={(event) => setAbroad('country', event.target.value)}
              />
            )}
          </Field>
          <Field label={t('file.home.field.city')} error={errorOf('home_country_address.city')}>
            {(control) => (
              <Input
                {...control}
                name="home_country_address.city"
                disabled={form.disabled}
                value={form.values.home_country_address.city}
                onChange={(event) => setAbroad('city', event.target.value)}
              />
            )}
          </Field>
          <Field label={t('file.home.field.address')} className="sm:col-span-2" error={errorOf('home_country_address.address')}>
            {(control) => (
              <Input
                {...control}
                name="home_country_address.address"
                disabled={form.disabled}
                value={form.values.home_country_address.address}
                onChange={(event) => setAbroad('address', event.target.value)}
              />
            )}
          </Field>
        </Group>
      ) : null}
    </div>
  );
}

function Group({ title, required, hint, error, children }: { title: string; required: boolean; hint: string; error?: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-3">
      <legend className="mb-1 text-sm font-semibold">
        {title}
        {required ? (
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        ) : null}
      </legend>
      <p className="text-xs text-muted-foreground">{hint}</p>
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{children}</div>
    </fieldset>
  );
}

/** The checked entry is kept in the form: it is sent with the next save (nothing is asked of the server here). */
const kept = async <T,>(input: T): Promise<ClientResult<T>> => ({ data: input, response: new Response(null, { status: 200 }) });

type Editing = { index: number | null } | null;
type ListItem = EmergencyContactInput | DependantInput | QualificationInput;

/** One list of the form (emergency contacts, family, qualifications): add, change and remove entries before saving. */
export function ListPart({ form, code, required }: { form: SpaceForm; code: ListCode; required: boolean }) {
  const { t } = usePeopleTranslation();
  const errorOf = useErrorOf(form);
  const [editing, setEditing] = useState<Editing>(null);
  // The button that opened the dialog gets the focus back when it closes (u731 backlog; some browsers do not focus a clicked button).
  const opener = useRef<HTMLButtonElement | null>(null);
  const open = (next: NonNullable<Editing>) => (event: MouseEvent<HTMLButtonElement>) => {
    opener.current = event.currentTarget;
    setEditing(next);
  };
  const close = () => {
    setEditing(null);
    requestAnimationFrame(() => opener.current?.focus());
  };
  const items: readonly ListItem[] = form.values[code];
  const max = LIST_MAX[code];
  const error = errorOf(code);

  function put(item: ListItem, index: number | null) {
    form.change((previous) => {
      const list = [...(previous[code] as readonly ListItem[])];
      if (index === null) list.push(item);
      else list[index] = item;
      return { ...previous, [code]: list } as SpaceValues;
    }, [code]);
    close();
  }
  const remove = (index: number) =>
    form.change((previous) => ({ ...previous, [code]: (previous[code] as readonly ListItem[]).filter((_, at) => at !== index) }) as SpaceValues, [code]);
  const current = editing && editing.index !== null ? (items[editing.index] ?? null) : null;

  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm text-muted-foreground">
        {t(`prehire.list.${code}.about`)}
        {required ? <span className="font-medium"> {t('prehire.list.required')}</span> : null}
      </p>
      {error ? <p className="text-sm font-medium text-danger-fg">{error}</p> : null}
      {items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t(`prehire.list.${code}.empty`)}</p>
      ) : (
        <ul aria-label={t(`prehire.section.${code === 'emergency_contacts' ? 'EMERGENCY_CONTACTS' : code === 'dependants' ? 'DEPENDANTS' : 'EDUCATION'}`)} className="flex flex-col gap-2">
          {items.map((item, index) => (
            <li key={index} className="flex flex-wrap items-center justify-between gap-2 rounded-input border border-border px-3 py-2">
              <ItemLine code={code} item={item} />
              {form.disabled ? null : (
                <span className="flex gap-1">
                  <Button type="button" size="sm" variant="ghost" onClick={open({ index })}>
                    <PencilIcon aria-hidden="true" />
                    {t('common.edit')}
                    <span className="sr-only">: {itemName(item)}</span>
                  </Button>
                  <Button type="button" size="sm" variant="ghost" onClick={() => remove(index)}>
                    <Trash2Icon aria-hidden="true" />
                    {t('prehire.list.remove')}
                    <span className="sr-only">: {itemName(item)}</span>
                  </Button>
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
      {form.disabled ? null : (
        <div>
          <Button type="button" variant="outline" disabled={items.length >= max} onClick={open({ index: null })}>
            <PlusIcon aria-hidden="true" />
            {t(`prehire.list.${code}.add`)}
          </Button>
          {items.length >= max ? <p className="mt-1 text-xs text-muted-foreground">{t('prehire.list.full', { n: max })}</p> : null}
        </div>
      )}
      {editing && code === 'emergency_contacts' ? (
        <EmergencyDialog
          record={current as EmergencyContactInput | null}
          others={items as readonly EmergencyContactInput[]}
          send={kept}
          onClose={close}
          onSaved={(saved: EmergencyContactInput) => put(saved, editing.index)}
        />
      ) : editing && code === 'dependants' ? (
        <DependantDialog
          record={current as DependantInput | null}
          send={kept}
          onClose={close}
          onSaved={(saved: DependantInput) => put(saved, editing.index)}
        />
      ) : editing ? (
        <QualificationDialog
          record={current as QualificationInput | null}
          send={kept}
          onClose={close}
          onSaved={(saved: QualificationInput) => put(saved, editing.index)}
        />
      ) : null}
    </div>
  );
}

const itemName = (item: ListItem) => ('subject' in item ? item.subject : item.name);

export function ItemLine({ code, item }: { code: ListCode; item: ListItem }) {
  const { t } = usePeopleTranslation();
  if (code === 'emergency_contacts') {
    const contact = item as EmergencyContactInput;
    return (
      <span className="flex flex-col text-sm">
        <span className="font-medium">{contact.name}</span>
        <span className="text-muted-foreground">
          {t(`file.emergencyRelationship.${contact.relationship}`)} · <Ltr>{contact.phone}</Ltr>
        </span>
      </span>
    );
  }
  if (code === 'dependants') {
    const person = item as DependantInput;
    return (
      <span className="flex flex-col text-sm">
        <span className="font-medium">{person.name}</span>
        <span className="text-muted-foreground">{t(`file.dependantRelationship.${person.relationship}`)}</span>
      </span>
    );
  }
  const qualification = item as QualificationInput;
  return (
    <span className="flex flex-col text-sm">
      <span className="font-medium">{qualification.subject}</span>
      <span className="text-muted-foreground">{t(`file.level.${qualification.level}`)}</span>
    </span>
  );
}

/**
 * The PAPERS part: one upload box per paper of the company's list (the one attachment control; files go to
 * `/v1/files` with owner `prehire_paper` and pass its content and safety check). A paper counts once a file passed.
 */
export function PapersPart({ papers, errors, readOnly }: { papers: readonly PrehirePaper[]; errors: SpaceErrors; readOnly: boolean }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  if (papers.length === 0) return <p className="text-sm text-muted-foreground">{t('prehire.space.noPapers')}</p>;
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('prehire.space.papersHint')}</p>
      {papers.map((paper) => {
        const error = errors[`papers.${paper.id}`];
        return (
          <Attachments
            key={paper.id}
            ownerType={PAPER_OWNER_TYPE}
            ownerId={paper.id}
            title={pick(paper.name_ar, paper.name_en)}
            required={paper.required}
            error={error ? t(error) : undefined}
            readOnly={readOnly}
            mayCheckAgain={false}
          />
        );
      })}
    </div>
  );
}
