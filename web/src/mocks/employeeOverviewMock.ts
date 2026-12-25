import { addDays, daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { EmployeeOverview, FileGap, PresenceStatus } from '@/modules/people/file/overviewModel';
import type { Employee } from '@/modules/people/peopleTypes';
import { errorBody } from './employeeFileHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';

/** `GET /v1/people/employees/{id}/overview` of the mock (T-0210): SYNTHETIC data, the server's shape and rules. */

const WITHIN_DAYS = 90;
const at = (day: string, time: string) => `${day}T${time}:00Z`;
const STATUS: readonly PresenceStatus[] = ['AT_WORK', 'ON_LEAVE', 'NOT_CHECKED_IN', 'ABSENT', 'DAY_OFF'];

const refOf = ({ id, employee_code, full_name_ar, full_name_en }: Employee) => ({ id, employee_code, full_name_ar, full_name_en });

function missingOf(db: PeopleDb, employee: Employee): FileGap[] {
  const saudi = employee.nationality === 'SAU';
  const manager = db.employees.find((person) => person.id === employee.manager_id);
  const contracts = db.contracts.get(employee.id) ?? [];
  const documents = db.documents.get(employee.id) ?? [];
  const home = db.file.homes.get(employee.id);
  const gaps: Array<[FileGap, boolean]> = [
    ['NATIONAL_ID', saudi && !employee.national_id],
    ['IQAMA_NUMBER', !saudi && !employee.iqama_number],
    ['IDENTITY_DOCUMENT', !documents.some((document) => document.document_type === (saudi ? 'NATIONAL_ID' : 'IQAMA') && document.expiry_date)],
    ['CONTRACT', employee.status === 'ACTIVE' && !contracts.some((contract) => !contract.end_date || contract.end_date >= db.today)],
    ['IBAN', !employee.iban],
    ['MOBILE', !employee.mobile],
    ['BIRTH_DATE', !employee.birth_date],
    ['ORG_UNIT', !employee.org_unit_id],
    ['POSITION', !employee.position_id],
    ['MANAGER', !manager],
    ['MANAGER_INACTIVE', manager?.status === 'INACTIVE'],
    ['WORK_LOCATION', !db.job.places.get(employee.id)],
    ['EMERGENCY_CONTACT', !db.file.emergency.get(employee.id)?.length],
    ['NATIONAL_ADDRESS', !home?.national_address],
  ];
  return gaps.flatMap(([gap, missing]) => (missing ? [gap] : []));
}

function endingOf(db: PeopleDb, employee: Employee): EmployeeOverview['ending']['items'] {
  if (employee.status !== 'ACTIVE') return [];
  const contract = (db.contracts.get(employee.id) ?? []).at(-1);
  const found = [
    ...(db.documents.get(employee.id) ?? []).map((document) => ({
      kind: 'IDENTITY_DOCUMENT' as const,
      record_id: document.id,
      document_type: document.document_type,
      qualification_subject: null,
      date: document.expiry_date?.gregorian ?? null,
    })),
    ...(db.file.qualifications.get(employee.id) ?? []).map((qualification) => ({
      kind: 'QUALIFICATION' as const,
      record_id: qualification.id,
      document_type: null,
      qualification_subject: qualification.subject,
      date: qualification.expires_on ?? null,
    })),
    { kind: 'CONTRACT_END' as const, record_id: contract?.id ?? '', document_type: null, qualification_subject: null, date: contract?.end_date ?? null },
  ];
  return found
    .flatMap((item) => (item.date && daysBetween(db.today, item.date) <= WITHIN_DAYS ? [{ ...item, date: item.date, days_left: daysBetween(db.today, item.date) }] : []))
    .sort((a, b) => a.days_left - b.days_left);
}

/** The page as it is for somebody who may read every part. Tests change a copy. */
export function overviewOf(db: PeopleDb, employee: Employee): EmployeeOverview {
  const index = db.employees.indexOf(employee);
  const status: PresenceStatus = employee.status === 'ACTIVE' ? STATUS[index % STATUS.length]! : 'NOT_EMPLOYED';
  const unit = db.orgUnits.find((item) => item.id === employee.org_unit_id);
  const position = db.positions.find((item) => item.id === employee.position_id);
  const place = db.job.locations.find((item) => item.id === db.job.places.get(employee.id));
  const manager = db.employees.find((person) => person.id === employee.manager_id);
  const legal = MOCK_LEGAL_ENTITIES.find((item) => item.id === employee.legal_entity_id)!;
  const contract = (db.contracts.get(employee.id) ?? []).at(-1);
  const next = db.job.changes
    .filter((change) => change.employee.id === employee.id && change.status === 'SCHEDULED')
    .sort((a, b) => a.effective_date.localeCompare(b.effective_date))[0];
  const named = (item: { id: string; name_ar: string; name_en: string } | undefined) =>
    item ? { id: item.id, name_ar: item.name_ar, name_en: item.name_en } : null;
  const works = !['ON_LEAVE', 'DAY_OFF', 'NOT_EMPLOYED'].includes(status);
  return {
    as_of: db.today,
    employee: refOf(employee),
    status: employee.status,
    hire_date: employee.hire_date,
    end_date: employee.end_date,
    job: {
      legal_entity: named(legal)!,
      org_unit: named(unit),
      position: position ? { id: position.id, name_ar: position.title_ar, name_en: position.title_en } : null,
      work_location: named(place),
      manager: manager ? refOf(manager) : null,
      contract: contract
        ? {
            id: contract.id,
            contract_type: contract.contract_type,
            start_date: contract.start_date,
            end_date: contract.end_date,
            probation_end_date: contract.probation_end_date,
          }
        : null,
      next_change: next ? { id: next.id, effective_date: next.effective_date, fields: next.changes.map((change) => change.field) } : null,
    },
    today: {
      status,
      attendance: {
        state: 'OPEN',
        check_in: status === 'AT_WORK' ? at(db.today, '05:02') : null,
        check_out: null,
        shift_start: works ? at(db.today, '05:00') : null,
        shift_end: works ? at(db.today, '14:00') : null,
      },
      leave: {
        state: 'OPEN',
        current:
          status === 'ON_LEAVE'
            ? { leave_request_id: '0e210000-0000-4000-8000-000000000001', leave_type_code: 'ANNUAL', start_date: addDays(db.today, -2), end_date: addDays(db.today, 3) }
            : null,
        // T-0247: a private type the reader may not see comes as code `private`.
        next:
          status === 'ON_LEAVE'
            ? { leave_request_id: '0e210000-0000-4000-8000-000000000002', leave_type_code: 'private', start_date: addDays(db.today, 20), end_date: addDays(db.today, 29) }
            : null,
      },
    },
    missing: { state: 'OPEN', items: missingOf(db, employee), personal: 'OPEN' },
    ending: { state: 'OPEN', within_days: WITHIN_DAYS, items: endingOf(db, employee) },
    requests: { state: 'OPEN', items: [], more: false },
    tasks: { state: 'OPEN', items: [], more: false },
  };
}

export function overviewHandlers(db: PeopleDb): RequestHandler[] {
  return [
    http.get('*/v1/people/employees/:id/overview', ({ params }) => {
      const employee = db.employees.find((person) => person.id === params.id);
      return employee ? HttpResponse.json(overviewOf(db, employee)) : errorBody(404, 'NOT_FOUND');
    }),
  ];
}
