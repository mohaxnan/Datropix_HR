import { MailIcon, PhoneIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { nationalityName } from '../nationalities';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { HomeCountryDialog, NationalAddressDialog, PersonalEmailDialog } from './contactDialogs';
import {
  type Dependant,
  type EmergencyContact,
  type EmployeeHome,
  MAX_DEPENDANTS,
  MAX_EMERGENCY_CONTACTS,
  type NationalAddress,
  fileApi,
} from './fileApi';
import { contactLinkClasses, mailHref, telHref } from './links';
import { AddButton, FilePart, JoinedParts, MissingLine, OpenedPart, PartState, PrivatePart, RowActions } from './fileUi';
import { DeleteRecordDialog, DependantDialog, EmergencyDialog } from './recordDialogs';

/**
 * Home, emergency contacts and family (T-0200). They need their own right and every opening is
 * recorded, so each part loads only when the user asks for it.
 */
export function PrivateParts({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const { can } = usePermissions();
  const mayRead = can(PERMISSION.personalRead);
  const mayWrite = mayRead && can(PERMISSION.personalWrite);
  const parts = [
    { key: 'home', Part: HomePart },
    { key: 'emergency', Part: EmergencyPart },
    { key: 'family', Part: FamilyPart },
  ] as const;
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('file.private.note')}</p>
      {parts.map(({ key, Part }) => (
        <PrivatePart key={key} title={t(`file.${key}.title`)} description={t(`file.${key}.about`)} mayRead={mayRead}>
          {() => (
            <OpenedPart label={t(`file.${key}.title`)}>
              <Part employeeId={employeeId} mayWrite={mayWrite} />
            </OpenedPart>
          )}
        </PrivatePart>
      ))}
    </div>
  );
}

interface PartProps {
  employeeId: string;
  mayWrite: boolean;
}

/** Building and street, district, then city and codes, as far as they are known. */
function addressParts(address: NationalAddress): string[] {
  const join = (...parts: Array<string | null | undefined>) => parts.filter(Boolean).join(' ');
  return [
    join(address.building_no, address.street),
    address.district ?? '',
    join(address.city, address.postal_code, address.additional_no && `- ${address.additional_no}`),
  ];
}

function HomePart({ employeeId, mayWrite }: PartProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { locale } = useBilingual();
  const { state, reload, setData } = useApiLoad(() => fileApi.getHome(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<'email' | 'national' | 'abroad' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const saved = (home: EmployeeHome) => {
    setData(home);
    setEditing(null);
    setNotice(t('file.saved'));
  };
  const dialog = (home: EmployeeHome) => {
    const props = { employeeId, home, onClose: () => setEditing(null), onSaved: saved };
    if (editing === 'email') return <PersonalEmailDialog {...props} />;
    if (editing === 'national') return <NationalAddressDialog {...props} />;
    return editing === 'abroad' ? <HomeCountryDialog {...props} /> : null;
  };
  return (
    <FilePart title={t('file.home.title')} description={t('file.home.about')} notice={notice}>
      <PartState state={state} reload={reload}>
        {(home) => (
          <>
            <dl className="flex flex-col divide-y divide-border">
              <HomeRow
                label={t('file.home.national')}
                missing={t('file.home.nationalMissing')}
                onEdit={mayWrite ? () => setEditing('national') : undefined}
              >
                {home.national_address ? (
                  <>
                    {home.national_address.short_address ? (
                      <span className="block">
                        <Ltr>{home.national_address.short_address}</Ltr>
                      </span>
                    ) : null}
                    <JoinedParts parts={addressParts(home.national_address)} />
                  </>
                ) : null}
              </HomeRow>
              <HomeRow label={t('file.home.email')} missing={t('file.home.emailMissing')} onEdit={mayWrite ? () => setEditing('email') : undefined}>
                {home.personal_email ? (
                  <a href={mailHref(home.personal_email)} className={contactLinkClasses}>
                    <MailIcon className="size-4" aria-hidden="true" />
                    <bdi dir="ltr" className="break-all">
                      {home.personal_email}
                    </bdi>
                  </a>
                ) : null}
              </HomeRow>
              <HomeRow label={t('file.home.abroad')} missing={t('file.home.abroadMissing')} onEdit={mayWrite ? () => setEditing('abroad') : undefined}>
                {home.home_country_address ? (
                  <JoinedParts
                    parts={[
                      home.home_country_address.address,
                      home.home_country_address.city,
                      nationalityName(home.home_country_address.country, locale),
                    ]}
                  />
                ) : null}
              </HomeRow>
            </dl>
            {dialog(home)}
          </>
        )}
      </PartState>
    </FilePart>
  );
}

function HomeRow({ label, missing, onEdit, children }: { label: string; missing: string; onEdit?: () => void; children: ReactNode }) {
  const { t } = usePeopleTranslation();
  return (
    <div className="flex flex-wrap items-start justify-between gap-2 py-3 first:pt-0 last:pb-0">
      <div className="flex min-w-0 flex-col gap-1">
        <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
        <dd className="text-sm">{children ?? <span className="text-muted-foreground">{missing}</span>}</dd>
      </div>
      {onEdit ? (
        children ? (
          <RowActions name={label} onEdit={onEdit} />
        ) : (
          <AddButton label={t('file.addNamed', { name: label })} onClick={onEdit} />
        )
      ) : null}
    </div>
  );
}

type Editing<T> = { kind: 'add' } | { kind: 'edit' | 'delete'; record: T } | null;

/** Puts a saved record into the list in place, or at its end. */
function withRecord<T extends { id: string }>(items: readonly T[], saved: T): T[] {
  return items.some((item) => item.id === saved.id) ? items.map((item) => (item.id === saved.id ? saved : item)) : [...items, saved];
}

function EmergencyPart({ employeeId, mayWrite }: PartProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => fileApi.listEmergency(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<Editing<EmergencyContact>>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const items = state.status === 'ready' ? state.data.items : [];
  // A saved list is shown without loading it again: that would count as one more opening.
  const show = (next: EmergencyContact[], message: string) => {
    setData({ items: next.toSorted((a, b) => a.call_order - b.call_order) });
    setEditing(null);
    setNotice(message);
  };
  const add = <AddButton label={t('file.emergency.add')} onClick={() => setEditing({ kind: 'add' })} />;
  return (
    <FilePart
      title={t('file.emergency.title')}
      description={t('file.emergency.about')}
      notice={notice}
      action={mayWrite && items.length > 0 && items.length < MAX_EMERGENCY_CONTACTS ? add : null}
    >
      <PartState state={state} reload={reload}>
        {() =>
          items.length === 0 ? (
            <MissingLine text={t('file.emergency.missing')} action={mayWrite ? add : null} />
          ) : (
            <ol className="flex flex-col divide-y divide-border">
              {items.map((contact) => (
                <li key={contact.id} className="flex flex-wrap items-start justify-between gap-2 py-3 first:pt-0 last:pb-0">
                  <div className="flex min-w-0 flex-col gap-1">
                    <span className="text-sm font-medium">
                      <bdi>{contact.name}</bdi>{' '}
                      <span className="font-normal text-muted-foreground">· {t(`file.emergencyRelationship.${contact.relationship}`)}</span>
                    </span>
                    <span className="text-xs text-muted-foreground">{t(`file.emergency.orderOption.${contact.call_order}`)}</span>
                    <span className="flex flex-wrap gap-x-4 gap-y-1">
                      {[contact.phone, contact.second_phone].map((phone) => (phone ? <PhoneLink key={phone} phone={phone} /> : null))}
                    </span>
                  </div>
                  {mayWrite ? (
                    <RowActions
                      name={contact.name}
                      onEdit={() => setEditing({ kind: 'edit', record: contact })}
                      onDelete={() => setEditing({ kind: 'delete', record: contact })}
                    />
                  ) : null}
                </li>
              ))}
            </ol>
          )
        }
      </PartState>
      {mayWrite && items.length >= MAX_EMERGENCY_CONTACTS ? (
        <p className="text-xs text-muted-foreground">{t('file.emergency.full', { n: MAX_EMERGENCY_CONTACTS })}</p>
      ) : null}
      {editing?.kind === 'delete' ? (
        <DeleteRecordDialog
          title={t('file.deleteTitle', { name: editing.record.name })}
          description={t('file.emergency.deleteDescription')}
          remove={() => fileApi.deleteEmergency(client, employeeId, editing.record.id)}
          onClose={() => setEditing(null)}
          onDeleted={() => show(items.filter((item) => item.id !== editing.record.id), t('file.deleted'))}
        />
      ) : editing ? (
        <EmergencyDialog
          record={editing.kind === 'edit' ? editing.record : null}
          send={(input) => fileApi.saveEmergency(client, employeeId, editing.kind === 'edit' ? editing.record.id : null, input)}
          others={items}
          onClose={() => setEditing(null)}
          onSaved={(saved) => show(withRecord(items, saved), t('file.saved'))}
        />
      ) : null}
    </FilePart>
  );
}

function PhoneLink({ phone }: { phone: string }) {
  return (
    <a href={telHref(phone)} className={contactLinkClasses}>
      <PhoneIcon className="size-4" aria-hidden="true" />
      <Ltr>{phone}</Ltr>
    </a>
  );
}

function FamilyPart({ employeeId, mayWrite }: PartProps) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { locale } = useBilingual();
  const { state, reload, setData } = useApiLoad(() => fileApi.listDependants(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<Editing<Dependant>>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const items = state.status === 'ready' ? state.data.items : [];
  const show = (next: Dependant[], message: string) => {
    setData({ items: next });
    setEditing(null);
    setNotice(message);
  };
  const add = <AddButton label={t('file.family.add')} onClick={() => setEditing({ kind: 'add' })} />;
  return (
    <FilePart
      title={t('file.family.title')}
      description={t('file.family.about')}
      notice={notice}
      action={mayWrite && items.length > 0 && items.length < MAX_DEPENDANTS ? add : null}
    >
      <PartState state={state} reload={reload}>
        {() =>
          items.length === 0 ? (
            <MissingLine text={t('file.family.missing')} action={mayWrite ? add : null} />
          ) : (
            <ul className="flex flex-col divide-y divide-border">
              {items.map((person) => (
                <li key={person.id} className="flex flex-wrap items-start justify-between gap-2 py-3 first:pt-0 last:pb-0">
                  <div className="flex min-w-0 flex-col gap-1.5">
                    <span className="text-sm font-medium">
                      <bdi>{person.name}</bdi>{' '}
                      <span className="font-normal text-muted-foreground">· {t(`file.dependantRelationship.${person.relationship}`)}</span>
                    </span>
                    <span className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
                      <span>
                        {person.birth_date
                          ? t('file.family.born', { date: dates.recorded(person.birth_date) })
                          : t('file.family.noBirthDate')}
                      </span>
                      <span>
                        {person.identity_number ? (
                          <>
                            {t('file.family.identity')} <Ltr>{`••••••${person.identity_number.slice(-4)}`}</Ltr>
                          </>
                        ) : (
                          t('file.family.noIdentity')
                        )}
                      </span>
                    </span>
                    <span className="text-xs text-muted-foreground">
                      {t('file.family.keptFor', {
                        purposes: person.purposes.map((purpose) => t(`file.purpose.${purpose}`)).join(locale === 'ar' ? '، ' : ', '),
                      })}
                    </span>
                  </div>
                  {mayWrite ? (
                    <RowActions
                      name={person.name}
                      onEdit={() => setEditing({ kind: 'edit', record: person })}
                      onDelete={() => setEditing({ kind: 'delete', record: person })}
                    />
                  ) : null}
                </li>
              ))}
            </ul>
          )
        }
      </PartState>
      {editing?.kind === 'delete' ? (
        <DeleteRecordDialog
          title={t('file.deleteTitle', { name: editing.record.name })}
          description={t('file.family.deleteDescription')}
          remove={() => fileApi.deleteDependant(client, employeeId, editing.record.id)}
          onClose={() => setEditing(null)}
          onDeleted={() => show(items.filter((item) => item.id !== editing.record.id), t('file.deleted'))}
        />
      ) : editing ? (
        <DependantDialog
          record={editing.kind === 'edit' ? editing.record : null}
          send={(input) => fileApi.saveDependant(client, employeeId, editing.kind === 'edit' ? editing.record.id : null, input)}
          onClose={() => setEditing(null)}
          onSaved={(saved) => show(withRecord(items, saved), t('file.saved'))}
        />
      ) : null}
    </FilePart>
  );
}
