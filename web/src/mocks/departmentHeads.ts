import type { EmployeeRef } from '@/modules/approvals/approvalsTypes';
import type { OrgUnit, OrgUnitHead, OrgUnitWithoutHead } from '@/modules/people/peopleTypes';
import type { PeopleDb } from './peopleData';

/**
 * The head of an org unit in the mock, by the server's rules (T-0171, `people/src/heads.rs`): a head can
 * approve when he is ACTIVE and has a user; otherwise the nearest unit above with such a head answers.
 */

export function headOf(db: PeopleDb, unitId: string): OrgUnitHead | null {
  const stored = db.heads.get(unitId);
  const employee = stored && db.employees.find((candidate) => candidate.id === stored.employee_id);
  if (!stored || !employee) return null;
  const { id, employee_code, full_name_ar, full_name_en } = employee;
  return {
    employee: { id, employee_code, full_name_ar, full_name_en },
    since: stored.since,
    issue: employee.status !== 'ACTIVE' ? 'INACTIVE' : db.memberships.has(employee.id) ? null : 'NO_USER',
  };
}

export function withHead(db: PeopleDb, unit: OrgUnit): OrgUnit {
  return { ...unit, head: headOf(db, unit.id) };
}

/** The unit, then each unit above it. A loop in `parent_id` ends the walk. */
function upFrom(db: PeopleDb, unitId: string | null): OrgUnit[] {
  const path: OrgUnit[] = [];
  let unit = db.orgUnits.find((candidate) => candidate.id === unitId);
  while (unit && !path.includes(unit)) {
    path.push(unit);
    const parent = unit.parent_id;
    unit = db.orgUnits.find((candidate) => candidate.id === parent);
  }
  return path;
}

/** `GET /v1/people/org-units/without-head`: by English name. */
export function unitsWithoutHead(db: PeopleDb): OrgUnitWithoutHead[] {
  return db.orgUnits
    .flatMap((unit): OrgUnitWithoutHead[] => {
      const head = headOf(db, unit.id);
      if (head && !head.issue) return [];
      const covering = upFrom(db, unit.id)
        .slice(1)
        .find((above) => headOf(db, above.id)?.issue === null);
      return [
        {
          org_unit_id: unit.id,
          code: unit.code,
          name_ar: unit.name_ar,
          name_en: unit.name_en,
          issue: head?.issue ?? 'NO_HEAD',
          active_employee_count: unit.active_employee_count,
          covered_by_org_unit_id: covering?.id ?? null,
        },
      ];
    })
    .sort((a, b) => a.name_en.localeCompare(b.name_en));
}

export interface MockHead {
  membershipId: string;
  employee: EmployeeRef;
}

/**
 * Who answers a «department head» step. `subjectRef` = employee id, or a membership id for somebody's own
 * request. Neither the requester nor the subject is ever the answer.
 */
export function departmentHeadFor(db: PeopleDb, subjectRef: string, requester: string): MockHead | null {
  const subject = db.employees.find((employee) => employee.id === subjectRef || db.memberships.get(employee.id) === subjectRef);
  if (!subject) return null;
  const excluded = [requester, db.memberships.get(subject.id)];
  for (const unit of upFrom(db, subject.org_unit_id)) {
    const head = headOf(db, unit.id);
    const membershipId = head && db.memberships.get(head.employee.id);
    if (head && !head.issue && membershipId && !excluded.includes(membershipId)) return { membershipId, employee: head.employee };
  }
  return null;
}
