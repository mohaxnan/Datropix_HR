import { addDays, daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Contract } from '@/modules/people/peopleTypes';
import type {
  ContractDecision,
  ContractDecisionInput,
  ContractEndTerms,
  LegalEffect,
  ReviewDecision,
  ReviewOpinionInput,
  ReviewRow,
  ReviewSubject,
} from '@/modules/people/reviews/reviewsApi';
import type { Schemas } from '@datropix/api-client';
import { addMonthsClamped } from '@/modules/people/reviews/reviewsModel';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';
import { lastDayPay } from './salaryChangeMock';

/**
 * MSW handlers for the contract and probation decisions (T-0211 S1), the rules of `people::contract_reviews`:
 * the latest contract of every ACTIVE person, probation ends 30 / contract ends 90 days ahead (or `within_days`),
 * late rows until somebody decides, the decision once, a renewal makes the next contract, END / NOT_RENEW open an
 * exit case first (403 without `eos.exit.manage`, 409 OPEN_CASE). The signed-in mock user is employee 0.
 */

type MovedDay = Schemas['MovedDay'];
type ReviewOpinion = Schemas['ReviewOpinion'];

interface Stored {
  opinion: ReviewOpinion | null;
  decision: ReviewDecision | null;
}

export interface ReviewMockDb {
  /** Contract id → its end terms; absent = no named periods, no clause. */
  terms: Map<string, ContractEndTerms>;
  /** Contract id → how many renewals in a row it is and the start of the first term. */
  renewals: Map<string, { renewal_no: number; first_start: string }>;
  /** Employee id → the days that pause his probation (holidays of R-PR-09 and approved sick leave). */
  pauses: Map<string, MovedDay[]>;
  /** `contract:subject:stage` → opinion and decision. */
  stored: Map<string, Stored>;
  decisions: ContractDecision[];
  /** Employees with an open exit case. */
  openExitCases: Set<string>;
  /** False: END / NOT_RENEW answer 403, as `eos::exit_cases::create` without `eos.exit.manage`. */
  mayOpenExitCases: boolean;
}

export function createReviewDb(): ReviewMockDb {
  return { terms: new Map(), renewals: new Map(), pauses: new Map(), stored: new Map(), decisions: [], openExitCases: new Set(), mayOpenExitCases: true };
}

let sequence = 0;
const newId = (prefix: string) => `${prefix}-0000-4000-8000-${String(++sequence).padStart(12, '0')}`;
const key = (contractId: string, subject: ReviewSubject, stage: number) => `${contractId}:${subject}:${stage}`;
const OWN_EMPLOYEE_INDEX = 0;

/** The latest contract of a person (latest start). */
export function latestContract(db: PeopleDb, employeeId: string): Contract | null {
  const list = db.contracts.get(employeeId) ?? [];
  return list.reduce<Contract | null>((latest, one) => (!latest || one.start_date > latest.start_date ? one : latest), null);
}

interface Due {
  subject: ReviewSubject;
  stage: number;
  plain: string;
  due: string;
  moved: MovedDay[];
  nextEnd: string | null;
}

/** `probation::end_of`: day 1 = the start; every paused day moves the end one day later. */
function endOf(start: string, days: number, pauses: MovedDay[]): { plain: string; end: string; moved: MovedDay[] } {
  const paused = new Map(pauses.map((day) => [day.date, day.reason]));
  const moved: MovedDay[] = [];
  let counted = 0;
  let day = start;
  for (;;) {
    const reason = paused.get(day);
    if (reason) moved.push({ date: day, reason });
    else if (++counted === days) return { plain: addDays(start, days - 1), end: day, moved };
    day = addDays(day, 1);
  }
}

function dues(reviews: ReviewMockDb, contract: Contract): Due[] {
  const found: Due[] = [];
  const stored = (subject: ReviewSubject, stage: number) => reviews.stored.get(key(contract.id, subject, stage));
  if (contract.probation_end_date) {
    const extended = [...reviews.stored.entries()].filter(([k, row]) => k.startsWith(`${contract.id}:PROBATION_END:`) && row.decision === 'EXTEND').length;
    const named = reviews.terms.get(contract.id)?.probation_periods;
    const periods = named && named.length > 0 ? named : [daysBetween(contract.start_date, contract.probation_end_date) + 1];
    const pauses = reviews.pauses.get(contract.employee_id) ?? [];
    if (extended < periods.length && !stored('PROBATION_END', extended)?.decision) {
      const through = (stage: number) => periods.slice(0, stage + 1).reduce((sum, days) => sum + days, 0);
      const end = endOf(contract.start_date, through(extended), pauses);
      found.push({
        subject: 'PROBATION_END',
        stage: extended,
        plain: end.plain,
        due: end.end,
        moved: end.moved,
        nextEnd: extended + 1 < periods.length ? endOf(contract.start_date, through(extended + 1), pauses).end : null,
      });
    }
  }
  if (contract.contract_type === 'FIXED' && contract.end_date && !stored('CONTRACT_END', 0)?.decision) {
    found.push({ subject: 'CONTRACT_END', stage: 0, plain: contract.end_date, due: contract.end_date, moved: [], nextEnd: null });
  }
  return found;
}

function offered(due: Due, today: string): ReviewDecision[] {
  if (due.subject === 'CONTRACT_END') return ['RENEW', 'NOT_RENEW'];
  const list: ReviewDecision[] = ['CONFIRM'];
  if (today <= due.due) {
    if (due.nextEnd) list.push('EXTEND');
    list.push('END');
  }
  return list;
}

function mayBecomeOpenEnded(reviews: ReviewMockDb, contract: Contract, saudi: boolean): boolean {
  const clause = reviews.terms.get(contract.id)?.renewal_clause_months ?? null;
  if (!saudi || clause === null || contract.contract_type !== 'FIXED' || !contract.end_date) return false;
  const renewal = reviews.renewals.get(contract.id);
  const first = renewal?.first_start ?? contract.start_date;
  const [year, rest] = [Number(first.slice(0, 4)), first.slice(4)];
  return (renewal?.renewal_no ?? 0) >= 3 || addDays(contract.end_date, 1) >= `${year + 4}${rest}`;
}

function legalEffect(reviews: ReviewMockDb, contract: Contract, subject: ReviewSubject, saudi: boolean): [LegalEffect, string] {
  if (subject === 'PROBATION_END') return ['PROBATION_OVER', 'R-PR-10'];
  if (!saudi) return ['RENEWED_SAME_PERIOD_IF_WORK_GOES_ON', 'R-CT-05'];
  if ((reviews.terms.get(contract.id)?.renewal_clause_months ?? null) === null) return ['OPEN_ENDED_IF_WORK_GOES_ON', 'R-CT-04'];
  if (mayBecomeOpenEnded(reviews, contract, saudi)) return ['OPEN_ENDED_IF_WORK_GOES_ON', 'R-CT-06'];
  return ['RENEWED_BY_CLAUSE_IF_WORK_GOES_ON', 'R-CT-06'];
}

function rowOf(db: PeopleDb, reviews: ReviewMockDb, contract: Contract, due: Due): ReviewRow {
  const employee = db.employees.find((one) => one.id === contract.employee_id)!;
  const saudi = employee.nationality === 'SAU';
  const late = db.today > due.due;
  const effect = late ? legalEffect(reviews, contract, due.subject, saudi) : null;
  return {
    employee_id: employee.id,
    employee_code: employee.employee_code,
    full_name_ar: employee.full_name_ar,
    full_name_en: employee.full_name_en,
    saudi,
    contract_id: contract.id,
    contract_type: contract.contract_type,
    contract_start_date: contract.start_date,
    subject: due.subject,
    stage: due.stage,
    due_date: due.due,
    plain_due_date: due.plain,
    moved_days: due.moved,
    days_left: daysBetween(db.today, due.due),
    late,
    legal_effect: effect?.[0] ?? null,
    legal_rule: effect?.[1] ?? null,
    may_become_open_ended: due.subject === 'CONTRACT_END' && mayBecomeOpenEnded(reviews, contract, saudi),
    renewal_no: reviews.renewals.get(contract.id)?.renewal_no ?? 0,
    offered: offered(due, db.today),
    opinion: reviews.stored.get(key(contract.id, due.subject, due.stage))?.opinion ?? null,
  };
}

function openDues(db: PeopleDb, reviews: ReviewMockDb): Array<{ contract: Contract; due: Due }> {
  return db.employees
    .filter((employee) => employee.status === 'ACTIVE')
    .flatMap((employee) => {
      const contract = latestContract(db, employee.id);
      return contract ? dues(reviews, contract).map((due) => ({ contract, due })) : [];
    });
}

function sortRows(rows: ReviewRow[]): ReviewRow[] {
  return rows.sort(
    (a, b) =>
      Number(b.late) - Number(a.late) ||
      a.due_date.localeCompare(b.due_date) ||
      a.employee_code.localeCompare(b.employee_code) ||
      (a.subject === b.subject ? 0 : a.subject === 'PROBATION_END' ? -1 : 1),
  );
}

const invalid = (field: string, code: string) => errorBody(400, 'VALIDATION_FAILED', [{ field, code }]);
const conflict = (field: string, code: string) => errorBody(409, 'CONFLICT', [{ field, code }]);
const fits = (decision: ReviewDecision, subject: ReviewSubject) =>
  subject === 'PROBATION_END' ? ['CONFIRM', 'EXTEND', 'END'].includes(decision) : ['RENEW', 'NOT_RENEW'].includes(decision);

export function createContractReviewHandlers(db: PeopleDb, reviews: ReviewMockDb): RequestHandler[] {
  const own = (employeeId: string) => db.employees[OWN_EMPLOYEE_INDEX]?.id === employeeId;
  /** The open due of one contract and subject, or the refusal: 404 unknown, 409 NOT_DUE nothing open. */
  const findOpen = (employeeId: string, contractId: string, subject: ReviewSubject): { contract: Contract; due: Due } | Response => {
    if (!(db.contracts.get(employeeId) ?? []).some((one) => one.id === contractId)) return errorBody(404, 'NOT_FOUND');
    return openDues(db, reviews).find((one) => one.contract.id === contractId && one.due.subject === subject) ?? conflict('subject', 'NOT_DUE');
  };
  const history = (employeeId: string, changes: Array<{ field: string; before: string | null; after: string | null }>) => {
    const event = {
      id: newId('0f500000'),
      employee_id: employeeId,
      event_type: 'CONTRACT_CHANGE' as const,
      effective_date: db.today,
      changes,
      created_at: new Date().toISOString(),
    };
    db.events.set(employeeId, [event, ...(db.events.get(employeeId) ?? [])]);
    return event.id;
  };

  return [
    http.get('*/v1/people/contract-reviews', ({ request }) => {
      const raw = new URL(request.url).searchParams.get('within_days');
      const within = raw === null ? null : Number(raw);
      if (within !== null && !(Number.isInteger(within) && within >= 1 && within <= 365)) return invalid('within_days', 'OUT_OF_RANGE');
      const items = openDues(db, reviews)
        .filter(({ due }) => daysBetween(db.today, due.due) <= (within ?? (due.subject === 'PROBATION_END' ? 30 : 90)))
        .map(({ contract, due }) => rowOf(db, reviews, contract, due));
      return HttpResponse.json({ as_of: db.today, items: sortRows(items) });
    }),
    http.post('*/v1/people/contract-reviews/opinion', async ({ request }) => {
      const input = (await request.json()) as ReviewOpinionInput;
      if (!fits(input.opinion, input.subject)) return invalid('opinion', 'NOT_FOR_SUBJECT');
      const note = input.note?.trim() ?? null;
      if (note !== null && (note.length === 0 || [...note].length > 500)) return invalid('note', 'INVALID_VALUE');
      if (own(input.employee_id)) return conflict('employee_id', 'OWN_RECORD');
      const open = findOpen(input.employee_id, input.contract_id, input.subject);
      if (open instanceof Response) return open;
      const { contract, due } = open;
      const k = key(contract.id, due.subject, due.stage);
      reviews.stored.set(k, { decision: null, opinion: { opinion: input.opinion, note, recorded_at: new Date().toISOString() } });
      return HttpResponse.json(rowOf(db, reviews, contract, due));
    }),
    http.post('*/v1/people/contract-reviews/decision', async ({ request }) => {
      const input = (await request.json()) as ContractDecisionInput;
      if (own(input.employee_id)) return conflict('employee_id', 'OWN_RECORD');
      const open = findOpen(input.employee_id, input.contract_id, input.subject);
      if (open instanceof Response) return open;
      const { contract, due } = open;
      const employee = db.employees.find((one) => one.id === input.employee_id)!;
      const saudi = employee.nationality === 'SAU';
      if (!fits(input.decision, input.subject)) return invalid('decision', 'NOT_FOR_SUBJECT');
      const details: Array<{ field: string; code: string }> = [];
      const reason = input.reason.trim();
      if (!reason || [...reason].length > 500) details.push({ field: 'reason', code: 'INVALID_VALUE' });
      if (!offered(due, db.today).includes(input.decision)) {
        details.push({ field: 'decision', code: db.today > due.due ? 'PROBATION_OVER' : 'NO_NEXT_PERIOD' });
      }
      const ends = input.decision === 'END' || input.decision === 'NOT_RENEW';
      if (!ends && input.last_working_day) details.push({ field: 'last_working_day', code: 'NOT_ALLOWED' });
      const lastDay = ends
        ? (input.last_working_day ?? (input.decision === 'END' ? db.today : due.due > db.today ? due.due : db.today))
        : null;
      if (lastDay && lastDay < db.today) details.push({ field: 'last_working_day', code: 'BEFORE_TODAY' });
      else if (lastDay && input.decision === 'END' && lastDay > due.due && db.today <= due.due) {
        details.push({ field: 'last_working_day', code: 'PROBATION_OVER' });
      } else if (lastDay && input.decision === 'NOT_RENEW' && lastDay > due.due && db.today <= due.due) {
        details.push({ field: 'last_working_day', code: 'LAST_DAY_AFTER_END' });
      }
      let next: Contract | null = null;
      if (input.decision === 'RENEW') {
        const terms = input.renewal;
        if (!terms) details.push({ field: 'renewal', code: 'REQUIRED' });
        else {
          const type = terms.contract_type ?? 'FIXED';
          const start = addDays(contract.end_date!, 1);
          const clause = reviews.terms.get(contract.id)?.renewal_clause_months ?? null;
          if (type === 'INDEFINITE' && !saudi) details.push({ field: 'renewal.contract_type', code: 'NON_SAUDI_FIXED_ONLY' });
          if (type === 'INDEFINITE' && terms.end_date) details.push({ field: 'renewal.end_date', code: 'NOT_ALLOWED' });
          const end =
            type === 'INDEFINITE'
              ? null
              : (terms.end_date ??
                (clause ? addDays(addMonthsClamped(start, clause), -1) : addDays(start, daysBetween(contract.start_date, contract.end_date!))));
          if (end && end < start) details.push({ field: 'renewal.end_date', code: 'BEFORE_START_DATE' });
          const hours = terms.weekly_hours ?? contract.weekly_hours;
          if (hours < 1 || hours > 72) details.push({ field: 'renewal.weekly_hours', code: 'OUT_OF_RANGE' });
          // The pay of the last day, also when it starts after today (T-0278 S0).
          const last = lastDayPay(db, contract);
          const basic = terms.basic_salary ?? last.basic_salary;
          const housing = terms.housing_allowance ?? last.housing_allowance;
          const other = terms.other_allowances ?? last.other_allowances;
          for (const [field, amount] of [['basic_salary', basic], ['housing_allowance', housing], ['other_allowances', other]] as const) {
            if (amount < 0) details.push({ field: `renewal.${field}`, code: 'NEGATIVE' });
          }
          const now = new Date().toISOString();
          next = {
            id: newId('0f600000'),
            employee_id: employee.id,
            contract_type: type,
            start_date: start,
            end_date: end,
            probation_end_date: null,
            weekly_hours: hours,
            basic_salary: basic,
            housing_allowance: housing,
            other_allowances: other,
            total_salary: basic + housing + other,
            created_at: now,
            updated_at: now,
          };
        }
      } else if (input.renewal) details.push({ field: 'renewal', code: 'NOT_ALLOWED' });
      if (details.length > 0) return errorBody(400, 'VALIDATION_FAILED', details);

      // The api opens the exit case first (T-0152), with the right of the eos module.
      let exitCaseId: string | null = null;
      if (ends) {
        if (!reviews.mayOpenExitCases) return errorBody(403, 'FORBIDDEN');
        if (reviews.openExitCases.has(employee.id)) return conflict('employee_id', 'OPEN_CASE');
        reviews.openExitCases.add(employee.id);
        exitCaseId = newId('0e900000');
      }
      const k = key(contract.id, due.subject, due.stage);
      if (reviews.stored.get(k)?.decision) return conflict('decision', 'ALREADY_DECIDED');
      const newProbationEnd = input.decision === 'EXTEND' ? due.nextEnd : null;
      let historyEventId: string;
      if (next) {
        db.contracts.set(employee.id, [next, ...(db.contracts.get(employee.id) ?? [])]);
        const renewal = reviews.renewals.get(contract.id);
        reviews.renewals.set(next.id, { renewal_no: (renewal?.renewal_no ?? 0) + 1, first_start: renewal?.first_start ?? contract.start_date });
        const clause = reviews.terms.get(contract.id)?.renewal_clause_months ?? null;
        if (clause !== null) reviews.terms.set(next.id, { probation_periods: null, renewal_clause_months: clause });
        historyEventId = history(employee.id, [{ field: 'contract_decision', before: null, after: 'RENEW' }]);
      } else {
        const changes: Array<{ field: string; before: string | null; after: string | null }> = [
          { field: 'contract_decision', before: null, after: input.decision },
        ];
        if (newProbationEnd) {
          changes.push({ field: 'probation_end_date', before: due.due, after: newProbationEnd });
          // R1 of the review: the contract's own probation end moves with an EXTEND.
          db.contracts.set(
            employee.id,
            (db.contracts.get(employee.id) ?? []).map((one) => (one.id === contract.id ? { ...one, probation_end_date: newProbationEnd } : one)),
          );
        }
        if (lastDay) changes.push({ field: 'last_working_day', before: null, after: lastDay });
        historyEventId = history(employee.id, changes);
      }
      reviews.stored.set(k, { opinion: reviews.stored.get(k)?.opinion ?? null, decision: input.decision });
      const decision: ContractDecision = {
        id: newId('0f700000'),
        employee_id: employee.id,
        contract_id: contract.id,
        subject: due.subject,
        stage: due.stage,
        due_date: due.due,
        decision: input.decision,
        reason,
        decided_on: db.today,
        new_probation_end_date: newProbationEnd,
        last_working_day: lastDay,
        next_contract: next,
        exit_case_id: exitCaseId,
        history_event_id: historyEventId,
      };
      reviews.decisions.push(decision);
      return HttpResponse.json(decision, { status: 201 });
    }),
    http.get('*/v1/people/employees/:id/contracts/:contractId/end-terms', ({ params }) => {
      const contract = (db.contracts.get(String(params.id)) ?? []).find((one) => one.id === params.contractId);
      if (!contract) return errorBody(404, 'NOT_FOUND');
      return HttpResponse.json(reviews.terms.get(contract.id) ?? { probation_periods: null, renewal_clause_months: null });
    }),
    http.put('*/v1/people/employees/:id/contracts/:contractId/end-terms', async ({ params, request }) => {
      const contract = (db.contracts.get(String(params.id)) ?? []).find((one) => one.id === params.contractId);
      if (!contract) return errorBody(404, 'NOT_FOUND');
      if (own(contract.employee_id)) return conflict('employee_id', 'OWN_RECORD');
      const input = (await request.json()) as ContractEndTerms;
      const before = reviews.terms.get(contract.id) ?? { probation_periods: null, renewal_clause_months: null };
      const periodsChange = JSON.stringify(before.probation_periods) !== JSON.stringify(input.probation_periods);
      const decided = [...reviews.stored.entries()].some(([k, row]) => k.startsWith(`${contract.id}:PROBATION_END:`) && row.decision);
      if (periodsChange && decided) return conflict('probation_periods', 'DECIDED');
      const details: Array<{ field: string; code: string }> = [];
      const periods = periodsChange ? input.probation_periods : null;
      if (periods) {
        if (!contract.probation_end_date) details.push({ field: 'probation_periods', code: 'NO_PROBATION' });
        else {
          if (periods.length === 0 || periods.length > 3) details.push({ field: 'probation_periods', code: 'COUNT' });
          if (periods.some((days) => days < 1)) details.push({ field: 'probation_periods', code: 'NOT_POSITIVE' });
          if (periods.reduce((sum, days) => sum + days, 0) > 180) details.push({ field: 'probation_periods', code: 'TOO_LONG' });
          if (periods[0] !== daysBetween(contract.start_date, contract.probation_end_date) + 1) {
            details.push({ field: 'probation_periods', code: 'FIRST_PERIOD_MISMATCH' });
          }
        }
      }
      const months = input.renewal_clause_months;
      if (months !== null && (months < 1 || months > 120)) details.push({ field: 'renewal_clause_months', code: 'OUT_OF_RANGE' });
      if (details.length > 0) return errorBody(400, 'VALIDATION_FAILED', details);
      reviews.terms.set(contract.id, { probation_periods: input.probation_periods, renewal_clause_months: months });
      return HttpResponse.json(reviews.terms.get(contract.id));
    }),
  ];
}

/**
 * The demo (and the screen tests): seven people with a date to decide, everything else decided earlier so the list
 * shows only them. Their latest contract is replaced; nobody else's data changes.
 */
export function seedContractReviews(db: PeopleDb, reviews: ReviewMockDb): void {
  const today = db.today;
  const replace = (index: number, contract: Omit<Contract, 'id' | 'employee_id' | 'total_salary' | 'created_at' | 'updated_at'>) => {
    const employee = db.employees[index]!;
    const id = `0f800000-0000-4000-8000-${String(index + 1).padStart(12, '0')}`;
    const made: Contract = {
      ...contract,
      id,
      employee_id: employee.id,
      total_salary: contract.basic_salary + contract.housing_allowance + contract.other_allowances,
      created_at: `${contract.start_date}T08:00:00Z`,
      updated_at: `${contract.start_date}T08:00:00Z`,
    };
    if (contract.probation_end_date) {
      db.employees = db.employees.map((one) => (one.id === employee.id ? { ...one, hire_date: contract.start_date } : one));
      db.contracts.set(employee.id, [made]);
    } else {
      db.contracts.set(employee.id, [made, ...(db.contracts.get(employee.id) ?? [])]);
    }
    return made;
  };
  const pay = { weekly_hours: 48, basic_salary: 900000, housing_allowance: 225000, other_allowances: 50000 };
  // Everything that was due before is decided, so only the seven below wait.
  for (const { contract, due } of openDues(db, reviews)) reviews.stored.set(key(contract.id, due.subject, due.stage), { opinion: null, decision: due.subject === 'PROBATION_END' ? 'CONFIRM' : 'RENEW' });

  // Probation in two named periods (90 + 60); one sick day moved the end a day: CONFIRM, EXTEND, END.
  const twoPeriods = replace(3, { contract_type: 'INDEFINITE', start_date: addDays(today, -75), end_date: null, probation_end_date: addDays(today, 14), ...pay });
  reviews.terms.set(twoPeriods.id, { probation_periods: [90, 60], renewal_clause_months: null });
  reviews.pauses.set(twoPeriods.employee_id, [{ date: addDays(today, -65), reason: 'SICK_LEAVE' }]);
  // One period, 20 days left: CONFIRM, END. A manager's opinion was recorded.
  const onePeriod = replace(9, { contract_type: 'INDEFINITE', start_date: addDays(today, -69), end_date: null, probation_end_date: addDays(today, 20), ...pay });
  reviews.stored.set(key(onePeriod.id, 'PROBATION_END', 0), {
    decision: null,
    opinion: { opinion: 'CONFIRM', note: 'Works well with the team.', recorded_at: `${addDays(today, -2)}T09:30:00Z` },
  });
  // Probation passed 6 days ago without a decision: only CONFIRM.
  replace(10, { contract_type: 'INDEFINITE', start_date: addDays(today, -95), end_date: null, probation_end_date: addDays(today, -6), ...pay });
  // Non-Saudi, two-year contract ending in 40 days.
  replace(8, { contract_type: 'FIXED', start_date: addDays(today, -690), end_date: addDays(today, 40), probation_end_date: null, ...pay });
  // Saudi, one-year contract without a renewal clause, ended 3 days ago (R-CT-04).
  replace(12, { contract_type: 'FIXED', start_date: addDays(today, -368), end_date: addDays(today, -3), probation_end_date: null, ...pay });
  // Saudi, renewed three times by its 12-month clause: may become open-ended (R-CT-06).
  const clause = replace(13, { contract_type: 'FIXED', start_date: addDays(today, -295), end_date: addDays(today, 70), probation_end_date: null, ...pay });
  reviews.terms.set(clause.id, { probation_periods: null, renewal_clause_months: 12 });
  reviews.renewals.set(clause.id, { renewal_no: 3, first_start: addDays(today, -295 - 3 * 365) });
  // Non-Saudi contract that ended 10 days ago (R-CT-05).
  replace(14, { contract_type: 'FIXED', start_date: addDays(today, -375), end_date: addDays(today, -10), probation_end_date: null, ...pay });
}
