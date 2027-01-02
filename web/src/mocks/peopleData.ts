import type { FileUpdateColumn } from '@/modules/people/fileUpdate/fileUpdateModel';
import { addDays, civilDateToHijri, formatHijriParts, todayCivilDate } from '@datropix/date-utils';
import type { Contract, DocumentType, Employee, EmploymentEvent, IdentityDocument, OrgUnit, Position } from '@/modules/people/peopleTypes';
import { MOCK_ME } from './approvalsHandlers';
import { createAreaDb, seedPlaceAreas } from './areaHandlers';
import { type CatalogueDb, createCatalogueDb, seededCatalogueValues } from './catalogueHandlers';
import { type CustomFieldsDb, createCustomFieldsDb } from './customFieldsMock';
import type { DraftDb } from './draftHandlers';
import { type EmployeeFileDb, createEmployeeFileDb } from './employeeFileHandlers';
import type { FilesDb } from './filesHandlers';
import type { PrehireDb } from './prehireHandlers';
import { type GroupsDb, createGroupsDb } from './groupsHandlers';
import { type JobDb, createJobDb } from './jobChangeHandlers';
import { type ListMockDb, createListMockDb } from './employeeListMock';
import type { StructureMock } from './structureHandlers';
import { syntheticIban } from './synthetic';
import type { ReviewMockDb } from './contractReviewHandlers';

/**
 * SYNTHETIC people data in the T-0117 contract shapes, for the MSW mock (tests + `vite --mode mock`).
 * Every name, number and date is made up.
 */

const CREATED = '2026-01-01T09:00:00Z';

export const MOCK_LEGAL_ENTITIES = [
  { id: '0e000000-0000-4000-8000-000000000001', name_ar: 'شركة المثال للتجارة', name_en: 'Example Trading Co.', cr_number: '1010000001', mhrsd_establishment_no: '1-1000001' },
  { id: '0e000000-0000-4000-8000-000000000002', name_ar: 'مؤسسة النموذج للخدمات', name_en: 'Sample Services Est.', cr_number: null, mhrsd_establishment_no: null },
];

const unit = (n: number, name_ar: string, name_en: string, parent: number | null, count: number): OrgUnit => ({
  id: `0a000000-0000-4000-8000-00000000000${n}`,
  code: `U${n}`,
  name_ar,
  name_en,
  parent_id: parent === null ? null : `0a000000-0000-4000-8000-00000000000${parent}`,
  active_employee_count: count,
  created_at: CREATED,
  updated_at: CREATED,
});

export const MOCK_ORG_UNITS: OrgUnit[] = [
  unit(1, 'الإدارة العامة', 'Head Office', null, 2),
  unit(2, 'الموارد البشرية', 'Human Resources', 1, 4),
  unit(3, 'المالية', 'Finance', 1, 5),
  unit(4, 'العمليات', 'Operations', 1, 3),
  unit(5, 'فرع الرياض', 'Riyadh Branch', 4, 8),
  unit(6, 'فرع جدة', 'Jeddah Branch', 4, 6),
];

export const MOCK_POSITIONS: Position[] = (
  [
    ['أخصائي موارد بشرية', 'HR Specialist', '242301'],
    ['محاسب', 'Accountant', '241101'],
    ['مشرف عمليات', 'Operations Supervisor', null],
    ['مندوب مبيعات', 'Sales Representative', '332201'],
    ['مدير عام', 'General Manager', '112001'],
  ] as const
).map(([title_ar, title_en, ssco], index) => ({
  id: `0b000000-0000-4000-8000-00000000000${index + 1}`,
  title_ar,
  title_en,
  ssco_code: ssco,
  active_employee_count: 3 + index,
  created_at: CREATED,
  updated_at: CREATED,
}));

const FIRST_AR = ['أحمد', 'سارة', 'خالد', 'نورة', 'فهد', 'ريم', 'عبدالله', 'هند', 'ماجد', 'لينا'];
const FIRST_EN = ['Ahmad', 'Sara', 'Khalid', 'Noura', 'Fahad', 'Reem', 'Abdullah', 'Hind', 'Majed', 'Lina'];
const FAMILY_AR = ['المثالي', 'النموذجي', 'التجريبي'];
const FAMILY_EN = ['Almithali', 'Alnamuthaji', 'Altajribi'];

const pad = (n: number, width = 12) => String(n).padStart(width, '0');

export interface PeopleDb {
  employees: Employee[];
  documents: Map<string, IdentityDocument[]>;
  contracts: Map<string, Contract[]>;
  events: Map<string, EmploymentEvent[]>;
  /** `<event>:<employee>` of everybody who was told of a salary change. */
  told?: Set<string>;
  /** Copies of MOCK_ORG_UNITS / MOCK_POSITIONS (the mock's create/update change these, not the constants). */
  orgUnits: OrgUnit[];
  positions: Position[];
  /** The fuller file (T-0200): contact, home, emergency, family, qualifications. */
  file: EmployeeFileDb;
  /** The file store, for the papers of decisions (T-0208): `linkDecisionPapers` in `peopleHandlers.ts`. */
  files?: FilesDb;
  /** Dated job changes and work locations (T-0200). */
  job: JobDb;
  /** Head per org unit id (T-0171); `headOf` in `departmentHeads.ts` builds the API shape. */
  heads: Map<string, { employee_id: string; since: string }>;
  /** Employee id → his user in this company. An employee without one cannot sign in or approve. */
  memberships: Map<string, string>;
  /** People who are not entered completely yet, and the printed summaries (T-0210). */
  drafts: DraftDb;
  /** The company's own employee fields and their values (T-0238). */
  customFields: CustomFieldsDb;
  /** Employee groups (T-0172). */
  groups: GroupsDb;
  /** The employee list's reader and saved views (T-0239). */
  list: ListMockDb;
  /** The structure overview's reader and the assignments received (T-0263); made on first use. */
  structure?: StructureMock;
  /** Business units and grades (T-0249 S1). */
  catalogues: CatalogueDb;
  /** The new hire's own space and the company's form (T-0264 S1); made by `createPeopleHandlers` on first use. */
  prehire?: PrehireDb;
  /** Contract and probation decisions (T-0211 S1); made by `createPeopleHandlers` on first use. */
  reviews?: ReviewMockDb;
  /** Columns the caller may not change from a file (T-0151). */
  fileUpdate?: { refused: FileUpdateColumn[] };
  today: string;
}

function hijriRecorded(gregorian: string) {
  return { gregorian, hijri: formatHijriParts(civilDateToHijri(gregorian)), calendar_source: 'HIJRI' as const };
}
function gregorianRecorded(gregorian: string) {
  return { gregorian, hijri: null, calendar_source: 'GREGORIAN' as const };
}

export function employeeId(index: number): string {
  return `0c000000-0000-4000-8000-${pad(index + 1)}`;
}

/**
 * Seeded heads (org unit number → employee index): one who left and one without a user, so every warning shows.
 * Finance (3) has none. The signed-in mock user is employee 0.
 */
const SEED_HEADS: ReadonlyArray<readonly [number, number]> = [
  [1, 1],
  [2, 0],
  [4, 2],
  [5, 5],
  [6, 7],
];
const hasNoUser = (index: number) => index % 8 === 7;

/** A fresh synthetic data set (each test gets its own). Documents expire around `today`. */
export function createPeopleDb({ count = 32, today = todayCivilDate() }: { count?: number; today?: string } = {}): PeopleDb {
  const employees: Employee[] = [];
  const documents = new Map<string, IdentityDocument[]>();
  const contracts = new Map<string, Contract[]>();
  const events = new Map<string, EmploymentEvent[]>();
  const catalogues = createCatalogueDb(count > 1 ? employeeId(1) : null, createAreaDb(count > 2 ? employeeId(2) : null));
  for (let i = 0; i < count; i += 1) {
    const id = employeeId(i);
    const saudi = i % 3 !== 2;
    const orgUnit = MOCK_ORG_UNITS[(i % 5) + 1]!;
    const position = MOCK_POSITIONS[i % 4]!;
    const legal = MOCK_LEGAL_ENTITIES[i % 4 === 3 ? 1 : 0]!;
    const names = {
      first_name_ar: FIRST_AR[i % FIRST_AR.length]!,
      first_name_en: FIRST_EN[i % FIRST_EN.length]!,
      family_name_ar: FAMILY_AR[i % FAMILY_AR.length]!,
      family_name_en: FAMILY_EN[i % FAMILY_EN.length]!,
    };
    const hire_date = addDays('2020-01-05', i * 37);
    const inactive = i % 6 === 5;
    const idNumber = `${saudi ? 1 : 2}${pad(100000000 + i, 9)}`;
    employees.push({
      id,
      employee_code: `E${1001 + i}`,
      full_name_ar: `${names.first_name_ar} ${names.family_name_ar}`,
      full_name_en: `${names.first_name_en} ${names.family_name_en}`,
      ...names,
      second_name_ar: null,
      second_name_en: null,
      third_name_ar: null,
      third_name_en: null,
      gender: i % 2 === 0 ? 'MALE' : 'FEMALE',
      birth_date: saudi ? hijriRecorded(addDays('1990-03-01', i * 91)) : gregorianRecorded(addDays('1988-06-01', i * 53)),
      nationality: saudi ? 'SAU' : 'EGY',
      mobile: `05${pad(10000000 + i, 8)}`,
      national_id: saudi ? idNumber : null,
      iqama_number: saudi ? null : idNumber,
      passport_number: saudi ? null : `A${pad(1000000 + i, 7)}`,
      iban: i % 5 === 4 ? null : syntheticIban(pad(608010167519 + i, 18)),
      status: inactive ? 'INACTIVE' : 'ACTIVE',
      end_date: inactive ? addDays(hire_date, 500) : null,
      hire_date,
      legal_entity_id: legal.id,
      org_unit_id: orgUnit.id,
      position_id: position.id,
      manager_id: i === 0 ? null : employeeId(0),
      ...seededCatalogueValues(catalogues, i),
      created_at: CREATED,
      updated_at: CREATED,
    });
    // Expiry spread: already expired, within 30 days, within 60, later.
    const expiry = addDays(today, [-5, 12, 45, 200, 400][i % 5]!);
    const docType: DocumentType = saudi ? 'NATIONAL_ID' : 'IQAMA';
    const docs: IdentityDocument[] = [
      {
        id: `0d000000-0000-4000-8000-${pad(i * 2 + 1)}`,
        employee_id: id,
        document_type: docType,
        number: idNumber,
        issue_date: hijriRecorded(addDays(expiry, -1825)),
        expiry_date: saudi ? hijriRecorded(expiry) : gregorianRecorded(expiry),
        issue_place: saudi ? 'الرياض' : null,
        created_at: CREATED,
        updated_at: CREATED,
      },
    ];
    if (!saudi) {
      docs.push({
        id: `0d000000-0000-4000-8000-${pad(i * 2 + 2)}`,
        employee_id: id,
        document_type: 'PASSPORT',
        number: `A${pad(1000000 + i, 7)}`,
        issue_date: gregorianRecorded(addDays(today, -1000)),
        expiry_date: gregorianRecorded(addDays(today, 300 + i)),
        issue_place: null,
        created_at: CREATED,
        updated_at: CREATED,
      });
    }
    documents.set(id, docs);
    contracts.set(id, [
      {
        id: `0f000000-0000-4000-8000-${pad(i + 1)}`,
        employee_id: id,
        contract_type: saudi ? 'INDEFINITE' : 'FIXED',
        start_date: hire_date,
        end_date: saudi ? null : addDays(hire_date, 730),
        probation_end_date: addDays(hire_date, 89),
        weekly_hours: 48,
        basic_salary: 800000 + i * 10000,
        housing_allowance: 200000,
        other_allowances: 50000,
        total_salary: 1050000 + i * 10000,
        created_at: CREATED,
        updated_at: CREATED,
      },
    ]);
    events.set(id, [
      ...(i % 3 === 0
        ? [
            {
              id: `0f100000-0000-4000-8000-${pad(i * 2 + 2)}`,
              employee_id: id,
              event_type: 'TRANSFER' as const,
              effective_date: addDays(hire_date, 400),
              changes: [{ field: 'org_unit_id', before: MOCK_ORG_UNITS[1]!.id, after: orgUnit.id }],
              created_at: CREATED,
            },
          ]
        : []),
      {
        id: `0f100000-0000-4000-8000-${pad(i * 2 + 1)}`,
        employee_id: id,
        event_type: 'HIRE',
        effective_date: hire_date,
        changes: [],
        created_at: CREATED,
      },
    ]);
  }
  const memberships = new Map(
    employees.flatMap((employee, i) => (hasNoUser(i) ? [] : [[employee.id, i === 0 ? MOCK_ME : `0a200000-0000-4000-8000-${pad(i)}`] as const])),
  );
  const heads = new Map(
    SEED_HEADS.flatMap(([unitNumber, index]) => {
      const employee = employees[index];
      return employee ? [[MOCK_ORG_UNITS[unitNumber - 1]!.id, { employee_id: employee.id, since: addDays(employee.hire_date, 30) }] as const] : [];
    }),
  );
  const orgUnits = MOCK_ORG_UNITS.map((u) => ({ ...u }));
  const job = createJobDb(employees, today);
  seedPlaceAreas(catalogues, job.locations);
  return {
    employees,
    documents,
    contracts,
    events,
    orgUnits,
    positions: MOCK_POSITIONS.map((p) => ({ ...p })),
    file: createEmployeeFileDb(employees, today),
    job,
    heads,
    memberships,
    drafts: { drafts: [], prints: [] },
    customFields: createCustomFieldsDb(employees.map((employee) => employee.id)),
    groups: createGroupsDb({ employees, orgUnits }),
    list: createListMockDb(),
    catalogues,
    today,
  };
}
