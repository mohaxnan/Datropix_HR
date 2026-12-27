import { addDays, civilDateToHijri, formatHijriParts } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  Dependant,
  DependantInput,
  EmergencyContact,
  EmergencyContactInput,
  EmployeeContact,
  EmployeeHome,
  Qualification,
  QualificationInput,
} from '@/modules/people/file/fileApi';
import type { Employee } from '@/modules/people/peopleTypes';
import type { PeopleDb } from './peopleData';

/**
 * The fuller employee file (T-0200) for the MSW mock: SYNTHETIC data, the server's rules.
 * Employee 0 has everything, employee 1 half of it, the others nothing.
 */
export interface EmployeeFileDb {
  contacts: Map<string, EmployeeContact>;
  homes: Map<string, EmployeeHome>;
  emergency: Map<string, EmergencyContact[]>;
  dependants: Map<string, Dependant[]>;
  qualifications: Map<string, Qualification[]>;
  /** Every opening of a private part, as the audit log would have it (tests read it). */
  openings: Array<{ employee: string; part: 'home' | 'emergency' | 'family' }>;
}

const id = (group: string, n: number) => `0${group}000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

export function createEmployeeFileDb(employees: readonly Employee[], today: string): EmployeeFileDb {
  const [first, second] = employees;
  const db: EmployeeFileDb = {
    contacts: new Map(),
    homes: new Map(),
    emergency: new Map(),
    dependants: new Map(),
    qualifications: new Map(),
    openings: [],
  };
  if (first) {
    const born = addDays(today, -365 * 6);
    db.contacts.set(first.id, { work_email: 'ahmad@example.com', work_phone: '+966110000000', work_phone_extension: '120' });
    db.homes.set(first.id, {
      personal_email: 'ahmad.home@example.org',
      national_address: {
        short_address: 'ABCD1234',
        building_no: '1234',
        street: 'شارع المثال',
        district: 'حي النموذج',
        city: 'الرياض',
        postal_code: '12345',
        additional_no: '6789',
      },
      home_country_address: null,
    });
    db.emergency.set(first.id, [
      { id: id('1', 1), call_order: 1, name: 'نورة المثالي', relationship: 'SPOUSE', phone: '0500000001', second_phone: null },
      { id: id('1', 2), call_order: 2, name: 'سعد المثالي', relationship: 'SIBLING', phone: '0500000002', second_phone: '0110000002' },
    ]);
    db.dependants.set(first.id, [
      {
        id: id('2', 1),
        name: 'ليان المثالي',
        relationship: 'DAUGHTER',
        birth_date: { gregorian: born, hijri: formatHijriParts(civilDateToHijri(born)), calendar_source: 'HIJRI' },
        identity_number: '1100000099',
        purposes: ['MEDICAL_INSURANCE'],
      },
    ]);
    db.qualifications.set(first.id, [
      {
        id: id('3', 1),
        level: 'PROFESSIONAL_LICENSE',
        subject: 'رخصة ممارس سلامة',
        institution: 'معهد المثال',
        country: 'SAU',
        obtained_on: addDays(today, -700),
        expires_on: addDays(today, 30),
      },
      {
        id: id('3', 2),
        level: 'BACHELOR',
        subject: 'إدارة أعمال',
        institution: 'جامعة المثال',
        country: 'SAU',
        obtained_on: '2012-06-01',
        expires_on: null,
      },
    ]);
  }
  if (second) db.contacts.set(second.id, { work_email: 'sara@example.com', work_phone: null, work_phone_extension: null });
  return db;
}

export function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json(
    { error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } },
    { status },
  );
}

let sequence = 0;
/** A new record id (also for the records a published pre-hire file adds, T-0264 S2). */
export const newRecordId = () => `0e200000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`;
const newId = newRecordId;

export const emergencyRecord = (recordId: string, input: EmergencyContactInput): EmergencyContact => ({ second_phone: null, ...input, id: recordId });
export const dependantRecord = (recordId: string, input: DependantInput): Dependant => ({
  ...input,
  birth_date: input.birth_date ?? null,
  identity_number: input.identity_number ?? null,
  id: recordId,
});
export const qualificationRecord = (recordId: string, input: QualificationInput): Qualification => ({
  country: input.country ?? null,
  expires_on: input.expires_on ?? null,
  id: recordId,
  institution: input.institution ?? null,
  level: input.level,
  obtained_on: input.obtained_on ?? null,
  subject: input.subject,
});

type Section = 'emergency-contacts' | 'dependants' | 'qualifications';

/** List, add, replace and delete of one kind of record (the three work the same way). */
function recordHandlers<T extends { id: string }, I extends object>(
  people: PeopleDb,
  section: Section,
  records: Map<string, T[]>,
  { limit, make, onList }: { limit: number; make: (recordId: string, input: I) => T | Response; onList?: (employee: string) => void },
): RequestHandler[] {
  const path = `*/v1/people/employees/:id/${section}`;
  const known = (employee: unknown) => people.employees.some((e) => e.id === employee);
  const notFound = () => errorBody(404, 'NOT_FOUND');
  return [
    http.get(path, ({ params }) => {
      if (!known(params.id)) return notFound();
      onList?.(String(params.id));
      return HttpResponse.json({ items: records.get(String(params.id)) ?? [] });
    }),
    http.post(path, async ({ params, request }) => {
      if (!known(params.id)) return notFound();
      const list = records.get(String(params.id)) ?? [];
      if (list.length >= limit) return errorBody(409, 'CONFLICT', [{ field: section.replace('-', '_'), code: 'LIMIT_REACHED' }]);
      const record = make(newId(), (await request.json()) as I);
      if (record instanceof Response) return record;
      records.set(String(params.id), [...list, record]);
      return HttpResponse.json(record, { status: 201 });
    }),
    http.put(`${path}/:record`, async ({ params, request }) => {
      const list = records.get(String(params.id)) ?? [];
      if (!list.some((item) => item.id === params.record)) return notFound();
      const record = make(String(params.record), (await request.json()) as I);
      if (record instanceof Response) return record;
      records.set(String(params.id), list.map((item) => (item.id === record.id ? record : item)));
      return HttpResponse.json(record);
    }),
    http.delete(`${path}/:record`, ({ params }) => {
      const list = records.get(String(params.id)) ?? [];
      if (!list.some((item) => item.id === params.record)) return notFound();
      records.set(String(params.id), list.filter((item) => item.id !== params.record));
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}

const NO_CONTACT: EmployeeContact = { work_email: null, work_phone: null, work_phone_extension: null };
export const NO_HOME: EmployeeHome = { personal_email: null, national_address: null, home_country_address: null };

export function createEmployeeFileHandlers(people: PeopleDb): RequestHandler[] {
  const db = people.file;
  const find = (employee: unknown) => people.employees.find((e) => e.id === employee);
  const notFound = () => errorBody(404, 'NOT_FOUND');
  return [
    http.get('*/v1/people/employees/:id/contact', ({ params }) =>
      find(params.id) ? HttpResponse.json(db.contacts.get(String(params.id)) ?? NO_CONTACT) : notFound(),
    ),
    http.put('*/v1/people/employees/:id/contact', async ({ params, request }) => {
      if (!find(params.id)) return notFound();
      const contact = { ...NO_CONTACT, ...((await request.json()) as EmployeeContact) };
      const taken = [...db.contacts].some(
        ([other, value]) => other !== params.id && contact.work_email && value.work_email === contact.work_email && find(other)?.status === 'ACTIVE',
      );
      if (taken) return errorBody(409, 'CONFLICT', [{ field: 'work_email', code: 'DUPLICATE' }]);
      db.contacts.set(String(params.id), contact);
      return HttpResponse.json(contact);
    }),
    http.get('*/v1/people/employees/:id/home', ({ params }) => {
      if (!find(params.id)) return notFound();
      db.openings.push({ employee: String(params.id), part: 'home' });
      return HttpResponse.json(db.homes.get(String(params.id)) ?? NO_HOME);
    }),
    http.put('*/v1/people/employees/:id/home', async ({ params, request }) => {
      if (!find(params.id)) return notFound();
      const home = { ...NO_HOME, ...((await request.json()) as EmployeeHome) };
      db.homes.set(String(params.id), home);
      return HttpResponse.json(home);
    }),
    ...recordHandlers<EmergencyContact, EmergencyContactInput>(people, 'emergency-contacts', db.emergency, {
      limit: 5,
      make: emergencyRecord,
      onList: (employee) => db.openings.push({ employee, part: 'emergency' }),
    }),
    ...recordHandlers<Dependant, DependantInput>(people, 'dependants', db.dependants, {
      limit: 30,
      make: (recordId, input) =>
        input.purposes.length === 0
          ? errorBody(400, 'VALIDATION_FAILED', [{ field: 'purposes', code: 'REQUIRED' }])
          : dependantRecord(recordId, input),
      onList: (employee) => db.openings.push({ employee, part: 'family' }),
    }),
    ...recordHandlers<Qualification, QualificationInput>(people, 'qualifications', db.qualifications, {
      limit: 50,
      make: (recordId, input) =>
        input.obtained_on && input.expires_on && input.expires_on < input.obtained_on
          ? errorBody(400, 'VALIDATION_FAILED', [{ field: 'expires_on', code: 'BEFORE_OBTAINED_ON' }])
          : qualificationRecord(recordId, input),
    }),
  ];
}
