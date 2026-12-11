import { addDays, civilDateToHijri, formatHijriParts, todayCivilDate } from '@datropix/date-utils';
import type {
  DocumentType,
  Employee,
  EmployeeStatus,
  EmploymentContract,
  EmploymentEvent,
  IdentityDocument,
  NamedRef,
  OrgUnit,
  Position,
} from '@/modules/people/peopleTypes';

/**
 * SYNTHETIC people data for the MSW mock (tests + `vite --mode mock`). Every name, number and date is
 * made up; ID numbers only show their last 4 digits, as the real API does.
 */

export const MOCK_LEGAL_ENTITIES: NamedRef[] = [
  { id: 'le000000-0000-4000-8000-000000000001', name_ar: 'شركة المثال للتجارة', name_en: 'Example Trading Co.' },
  { id: 'le000000-0000-4000-8000-000000000002', name_ar: 'مؤسسة النموذج للخدمات', name_en: 'Sample Services Est.' },
];

const unit = (n: number, name_ar: string, name_en: string, parent: number | null, count: number): OrgUnit => ({
  id: `ou000000-0000-4000-8000-00000000000${n}`,
  name_ar,
  name_en,
  parent_id: parent === null ? null : `ou000000-0000-4000-8000-00000000000${parent}`,
  legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id,
  head: null,
  employee_count: count,
});

export const MOCK_ORG_UNITS: OrgUnit[] = [
  unit(1, 'الإدارة العامة', 'Head Office', null, 2),
  unit(2, 'الموارد البشرية', 'Human Resources', 1, 4),
  unit(3, 'المالية', 'Finance', 1, 5),
  unit(4, 'العمليات', 'Operations', 1, 3),
  unit(5, 'فرع الرياض', 'Riyadh Branch', 4, 8),
  unit(6, 'فرع جدة', 'Jeddah Branch', 4, 6),
];

const ref = (u: OrgUnit): NamedRef => ({ id: u.id, name_ar: u.name_ar, name_en: u.name_en });

export const MOCK_POSITIONS: Position[] = [
  ['HR-01', 'أخصائي موارد بشرية', 'HR Specialist', 1, '242301'],
  ['FIN-01', 'محاسب', 'Accountant', 2, '241101'],
  ['OPS-01', 'مشرف عمليات', 'Operations Supervisor', 3, null],
  ['OPS-02', 'مندوب مبيعات', 'Sales Representative', 4, '332201'],
  ['GM-01', 'مدير عام', 'General Manager', 0, '112001'],
].map(([code, title_ar, title_en, unitIndex, ssco], index) => ({
  id: `po000000-0000-4000-8000-00000000000${index + 1}`,
  code: code as string,
  title_ar: title_ar as string,
  title_en: title_en as string,
  org_unit: ref(MOCK_ORG_UNITS[unitIndex as number]!),
  ssco_code: ssco as string | null,
  status: 'ACTIVE' as const,
  employee_count: 3 + index,
}));

const FIRST_AR = ['أحمد', 'سارة', 'خالد', 'نورة', 'فهد', 'ريم', 'عبدالله', 'هند', 'ماجد', 'لينا'];
const FIRST_EN = ['Ahmad', 'Sara', 'Khalid', 'Noura', 'Fahad', 'Reem', 'Abdullah', 'Hind', 'Majed', 'Lina'];
const FAMILY_AR = ['المثالي', 'النموذجي', 'التجريبي'];
const FAMILY_EN = ['Almithali', 'Alnamuthaji', 'Altajribi'];
const STATUSES: EmployeeStatus[] = ['ACTIVE', 'ACTIVE', 'ACTIVE', 'ON_LEAVE', 'ACTIVE', 'TERMINATED', 'ACTIVE', 'SUSPENDED'];

function pad(n: number, width = 12): string {
  return String(n).padStart(width, '0');
}

export interface PeopleDb {
  employees: Employee[];
  documents: Map<string, IdentityDocument[]>;
  contracts: Map<string, EmploymentContract[]>;
  events: Map<string, EmploymentEvent[]>;
  today: string;
}

function hijriRecorded(gregorian: string) {
  return { gregorian, hijri: formatHijriParts(civilDateToHijri(gregorian)), calendar_source: 'HIJRI' as const };
}

/** A fresh synthetic data set (each test gets its own). `count` employees; documents expire around `today`. */
export function createPeopleDb({ count = 32, today = todayCivilDate() }: { count?: number; today?: string } = {}): PeopleDb {
  const employees: Employee[] = [];
  const documents = new Map<string, IdentityDocument[]>();
  const contracts = new Map<string, EmploymentContract[]>();
  const events = new Map<string, EmploymentEvent[]>();
  for (let i = 0; i < count; i += 1) {
    const id = `em000000-0000-4000-8000-${pad(i + 1)}`;
    const saudi = i % 3 !== 2;
    const orgUnit = MOCK_ORG_UNITS[(i % 5) + 1]!;
    const position = MOCK_POSITIONS[i % 4]!;
    const legal = MOCK_LEGAL_ENTITIES[i % 4 === 3 ? 1 : 0]!;
    const first_name_ar = FIRST_AR[i % FIRST_AR.length]!;
    const first_name_en = FIRST_EN[i % FIRST_EN.length]!;
    const family_name_ar = FAMILY_AR[i % FAMILY_AR.length]!;
    const family_name_en = FAMILY_EN[i % FAMILY_EN.length]!;
    const hire_date = addDays('2020-01-05', i * 37);
    const manager = i === 0 ? null : employees[0]!;
    employees.push({
      id,
      employee_code: `E${String(1001 + i)}`,
      full_name_ar: `${first_name_ar} ${family_name_ar}`,
      full_name_en: `${first_name_en} ${family_name_en}`,
      first_name_ar,
      second_name_ar: null,
      third_name_ar: null,
      family_name_ar,
      first_name_en,
      second_name_en: null,
      third_name_en: null,
      family_name_en,
      status: STATUSES[i % STATUSES.length]!,
      hire_date,
      legal_entity: legal,
      org_unit: ref(orgUnit),
      position: { id: position.id, name_ar: position.title_ar, name_en: position.title_en },
      gender: i % 2 === 0 ? 'MALE' : 'FEMALE',
      birth_date: saudi ? hijriRecorded(addDays('1990-03-01', i * 91)) : { gregorian: addDays('1988-06-01', i * 53), hijri: null, calendar_source: 'GREGORIAN' },
      nationality: saudi ? 'SA' : 'EG',
      marital_status: i % 2 === 0 ? 'MARRIED' : 'SINGLE',
      mobile: `05${pad(10000000 + i, 8)}`,
      work_email: `employee${i + 1}@example.com`,
      id_type: saudi ? 'NATIONAL_ID' : 'IQAMA',
      id_number_last4: pad(1000 + i, 4),
      iban_last4: i % 5 === 4 ? null : pad(2000 + i, 4),
      manager: manager
        ? {
            id: manager.id,
            employee_code: manager.employee_code,
            full_name_ar: manager.full_name_ar,
            full_name_en: manager.full_name_en,
          }
        : null,
    });
    // Expiry spread: already expired, within 30 days, within 60, later.
    const expiry = addDays(today, [-5, 12, 45, 200, 400][i % 5]!);
    const idDocType: DocumentType = saudi ? 'NATIONAL_ID' : 'IQAMA';
    const docs: IdentityDocument[] = [
      {
        id: `do000000-0000-4000-8000-${pad(i * 2 + 1)}`,
        type: idDocType,
        number_last4: pad(1000 + i, 4),
        issue_date: hijriRecorded(addDays(expiry, -1825)),
        expiry_date: saudi ? hijriRecorded(expiry) : { gregorian: expiry, hijri: null, calendar_source: 'GREGORIAN' },
        issuing_place: saudi ? 'الرياض' : null,
      },
    ];
    if (!saudi) {
      docs.push({
        id: `do000000-0000-4000-8000-${pad(i * 2 + 2)}`,
        type: 'PASSPORT',
        number_last4: pad(3000 + i, 4),
        issue_date: { gregorian: addDays(today, -1000), hijri: null, calendar_source: 'GREGORIAN' },
        expiry_date: { gregorian: addDays(today, 30 + i), hijri: null, calendar_source: 'GREGORIAN' },
        issuing_place: null,
      });
    }
    documents.set(id, docs);
    contracts.set(id, [
      {
        id: `co000000-0000-4000-8000-${pad(i + 1)}`,
        type: saudi ? 'INDEFINITE' : 'FIXED',
        start_date: hire_date,
        end_date: saudi ? null : addDays(hire_date, 730),
        probation_end: addDays(hire_date, 90),
        notice_period_days: 60,
        weekly_hours: 48,
        job_title_ar: position.title_ar,
        job_title_en: position.title_en,
      },
    ]);
    events.set(id, [
      { id: `ev000000-0000-4000-8000-${pad(i * 2 + 1)}`, type: 'HIRE', effective_date: hire_date, note_ar: null, note_en: null },
      ...(i % 3 === 0
        ? [
            {
              id: `ev000000-0000-4000-8000-${pad(i * 2 + 2)}`,
              type: 'TRANSFER' as const,
              effective_date: addDays(hire_date, 400),
              note_ar: 'نقل إلى ' + orgUnit.name_ar,
              note_en: 'Moved to ' + orgUnit.name_en,
            },
          ]
        : []),
    ]);
  }
  return { employees, documents, contracts, events, today };
}
