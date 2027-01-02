import { type ApiClient, type Schemas, createApiClient } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { getResponse, http, HttpResponse, type RequestHandler } from 'msw';
import {
  cancelByModuleMock,
  MOCK_COLLEAGUE,
  MOCK_HR,
  MOCK_MANAGER,
  MOCK_ME,
  createApprovalsDb,
  createApprovalsHandlers,
  linkRequestFiles,
  seedFileField,
  seedApprovedLoanRequest,
  seedOnBehalf,
  seedRejectedSettlement,
  submitMockRequest,
} from './approvalsHandlers';
import { seedCompanyNames } from './companyNameHandlers';
import { linkDamageFiles, seedDamage } from './custodyDamageMock';
import { createCustodyDb, createCustodyHandlers } from './custodyHandlers';
import { departmentHeadFor } from './departmentHeads';
import { seedDrafts } from './draftHandlers';
import { seedDisciplineDemo, seedReports } from './disciplineDemo';
import { createDisciplineDb, createDisciplineHandlers } from './disciplineHandlers';
import { configuredEmailDb, createEmailHandlers, demoEmailLog } from './emailHandlers';
import { differenceLine } from './settlementDifferencesMock';
import { salaryMonth } from './settlementSalaryMock';
import { addMockSettlement, createEosDb, createEosHandlers, giveMockExit, recalculateMockSettlement } from './eosHandlers';
import { addMockExitCase, confirmMockExitCase, createExitCasesDb, createExitCasesHandlers } from './exitCasesMock';
import { confirmMockExit, createExitPlansDb, createExitPlansHandlers } from './exitPlansMock';
import { createFilesDb, createFilesHandlers, seedFile } from './filesHandlers';
import { linkGroupsToApprovals, membersOf } from './groupsHandlers';
import { createBalanceYearDb, createBalanceYearHandlers, yearEndLine } from './leaveBalanceYearHandlers';
import { createEntitlementDb, createEntitlementHandlers } from './leaveEntitlementHandlers';
import { seedLeaveChanges } from './leaveChangeHandlers';
import { createInvitationsHandlers, seedInvitations } from './invitationsHandlers';
import { createLeaveDb, createLeaveHandlers } from './leaveHandlers';
import { createLettersDb, createLettersHandlers } from './lettersHandlers';
import { seedLoanEntities } from './loanEntityHandlers';
import { seedLoanTypes } from './loanTypeHandlers';
import { seedTransfers } from './transfersMock';
import { createLoansDb, createLoansHandlers, linkLoanPapers, linkSettlementFiles, loanGuard, seedConsents, seedRunLoans, seedRunPayouts } from './loansHandlers';
import { createMeDb, createMeHandlers } from './meHandlers';
import { createMePunchDb, createMePunchHandlers } from './mePunchHandlers';
import { consentNotifications, createNotificationsDb, createNotificationsHandlers, sampleNotifications } from './notificationsHandlers';
import { showInsuranceCases } from './insurancePeopleMock';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from './peopleData';
import { type GroupManagerMock, asGroupManager } from './groupRoleMock';
import { defaultGroupOf, groupOfEmployee, payGroupsOf, teamOf } from './payGroupsMock';
import { createPayrollDb, createPayrollHandlers, linkPayrollApprovals } from './payrollHandlers';
import { linkRunLoans, seedPaidPayout } from './runLoans';
import { createPrehireDb, joinSpace, openSpace, submitSpace } from './prehireHandlers';
import { recordByColleague } from './outsidePaymentsMock';
import { employeeAnswers, paidByColleague, trackRun } from './paymentsMock';
import { createPeopleHandlers, linkDecisionPapers } from './peopleHandlers';
import { createReviewDb, seedContractReviews } from './contractReviewHandlers';
import { createPunchPlacesDb, createPunchPlacesHandlers } from './punchPlacesHandlers';
import { createReportsDb, createReportsHandlers } from './reportsHandlers';
import { createScheduleDb, createScheduleHandlers } from './scheduleHandlers';
import { createAttendanceMock } from './runAttendanceMock';
import { createSettingsHandlers } from './settingsHandlers';
import { createSettlementSettingsDb, createSettlementSettingsHandlers } from './settlementSettingsMock';
import { createLateLeaveHandlers } from './lateLeaveMock';
import { createSickReviewHandlers } from './sickReviewMock';
import { createSheetBoardHandlers } from './sheetBoardHandlers';
import { createSheetDb, createSheetHandlers } from './sheetHandlers';
import { createCompanyTasksDb, createCompanyTasksHandlers, linkCompanyTasks } from './companyTasksMock';
import { createTaskRulesDb, createTaskRulesHandlers } from './taskRulesMock';
import { linkTaskRules } from './taskRunsMock';
import { createTasksDb, createTasksHandlers, seedAnswerTasks } from './tasksHandlers';
import { createTicketRequestHandlers, createTicketRequestsDb, seedTickets } from './ticketRequestHandlers';
import { createTripRequestHandlers, createTripRequestsDb, seedTrips } from './tripRequestHandlers';
import { seedOutsidePunches } from './outsidePunchHandlers';
import { seedOvertimeRequests } from './overtimeRequestHandlers';
import { seedShortAbsences } from './shortAbsenceHandlers';
import { createTimeDb, createTimeHandlers } from './timeHandlers';
import { linkPolicyGroups } from './timePoliciesHandlers';
import { createTodayHandlers } from './todayHandlers';
import { createUsersDb, createUsersHandlers } from './usersHandlers';

/**
 * The REAL generated client with MSW handlers as its network layer (no service worker needed).
 * A request no handler answers goes to `fallback` (the real network in the mock dev server).
 */
export function createMockApiClient(
  handlers: RequestHandler[],
  { baseUrl = 'http://api.test', fallback }: { baseUrl?: string; fallback?: (request: Request) => Promise<Response> } = {},
): ApiClient {
  return createApiClient({
    baseUrl,
    fetch: async (request: Request) => {
      const mocked = await getResponse(handlers, request);
      if (mocked) return mocked;
      if (fallback) return fallback(request);
      return HttpResponse.json(
        { error: { code: 'NOT_FOUND', message: 'no mock', request_id: null, details: [] } },
        { status: 404 },
      );
    },
  });
}

/** `vite --mode mock`: a synthetic signed-in user + the people mock, so the screens run without the API. */
export function createDemoApiClient(baseUrl: string): ApiClient {
  const people = createPeopleDb();
  seedDrafts(people);
  const approvals = createApprovalsDb();
  approvals.actsFor = true;
  // It waits for somebody else: to remind him, or to act while he is away.
  submitMockRequest(approvals, MOCK_COLLEAGUE, { request_type_code: 'leave.annual' }, '2026-12-07T08:00:00Z');
  const files = createFilesDb();
  linkRequestFiles(approvals, files);
  seedFileField(approvals, 'c_seed0001');
  const payroll = createPayrollDb({ people, files });
  showInsuranceCases(payroll.insurance, people.employees.map(({ id }) => id));
  linkPayrollApprovals(payroll, approvals);
  seedCompanyNames(payroll);
  // Who approves and who works on the runs of the first group (T-0250 S3).
  payGroupsOf(payroll).directory = () => approvals.members;
  Object.assign(teamOf(payroll, defaultGroupOf(payroll, MOCK_LEGAL_ENTITIES[0]!.id).id), {
    approvers: [MOCK_ME, MOCK_COLLEAGUE, MOCK_MANAGER],
    managers: [
      { membership_id: MOCK_ME, role: 'RUN_EXECUTOR' },
      { membership_id: MOCK_COLLEAGUE, role: 'PAYROLL_ACCOUNTANT' },
      { membership_id: MOCK_MANAGER, role: 'PAYROLL_ACCOUNTANT' },
      { membership_id: MOCK_HR, role: 'PAYMENT_OFFICER' },
    ],
  });
  const loans = createLoansDb({ people });
  linkLoanPapers(loans, files);
  linkSettlementFiles(loans, files);
  const consents = seedConsents(loans);
  // The run deducts the installments that are due (T-0279 S2).
  const runLoans = seedRunLoans(loans);
  seedLoanTypes(loans, runLoans.carried);
  seedLoanEntities(loans);
  seedRunPayouts(loans);
  linkRunLoans(payroll, loans);
  const paidWith = seedPaidPayout(payroll, loans);
  // Last month is locked: four people are paid, the others are still due.
  for (const run of payroll.runs.filter((one) => one.status === 'LOCKED')) {
    trackRun(payroll, run);
    const slips = payroll.payslips.get(run.id) ?? [];
    for (const slip of slips.slice(1, 5)) paidByColleague(payroll, run, slip);
    // One of them says that nothing arrived, one confirmed.
    if (slips[1]) employeeAnswers(payroll, run, slips[1], 'NOT_RECEIVED', 'راجعت البنك اليوم ولم يصل شيء.');
    if (slips[2]) employeeAnswers(payroll, run, slips[2], 'RECEIVED');
    seedTransfers(payroll, run);
  }
  // Two of them have a business trip paid by hand outside that run, and one an expense claim: the first trip is paid (S3m-4).
  for (const run of payroll.runs.filter((one) => one.status === 'LOCKED')) {
    const slips = payroll.payslips.get(run.id) ?? [];
    const trip = { code: 'ADD_READY_BUSINESS_TRIP', name_ar: 'رحلة عمل', name_en: 'Business trip' };
    const claim = { code: 'ADD_READY_EXPENSE_CLAIM', name_ar: 'مطالبة مالية', name_en: 'Expense claim' };
    if (slips[1]) slips[1].facts.outside_run = [{ ...trip, amount: 1_200_00 }];
    if (slips[2]) slips[2].facts.outside_run = [{ ...trip, amount: 850_00 }, { ...claim, amount: 320_00 }];
    // Somebody got more overtime by hand than is right now: nothing to pay (q1047-7).
    if (slips[3]) slips[3].facts.outside_run = [{ code: 'ATTENDANCE_DIFFERENCE_2026_11', name_ar: 'فرق العمل الإضافي نوفمبر 2026', name_en: 'Overtime difference, November 2026', amount: -90_00 }];
    if (slips[1]) recordByColleague(payroll, run, slips[1].employee_id, trip.code, 1_200_00, run.period_end);
  }
  paidWith?.();
  seedFile(files, 'loan_paper', runLoans.long.id, { name: 'loan-agreement-signed.pdf' });
  approvals.lastApproval = loanGuard(loans);
  linkDecisionPapers(people, files);
  // Contract and probation decisions (T-0211 S1): seven people with a date to decide.
  people.reviews = createReviewDb();
  seedContractReviews(people, people.reviews);
  // The new hire's space (T-0264 S1): the first draft was sent to its person. `localStorage['datropix.mock.prehire'] = '1'`
  // signs in as that person instead (a pre-hire session: only `/prehire`).
  people.prehire = createPrehireDb({ draftIds: () => people.drafts.drafts.map(({ id }) => id), files, today: people.today });
  people.prehire.form.papers = [
    { name_ar: 'صورة الهوية أو الإقامة', name_en: 'Copy of the ID or iqama', required: true },
    { name_ar: 'شهادة آخر مؤهل', name_en: 'Certificate of the latest qualification', required: false },
  ];
  const sentSpace = openSpace(people.prehire, people.drafts.drafts[0]!.id, 'new.hire@example.com', ['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS', 'PAPERS']);
  const asNewHire = (() => {
    try {
      return window.localStorage.getItem('datropix.mock.prehire') === '1';
    } catch {
      return false;
    }
  })();
  // HR's review (T-0264 S2): the second draft's new hire joined and sent his file (synthetic values).
  const sentFile = openSpace(people.prehire, people.drafts.drafts[1]!.id, 'second.hire@example.com', ['PERSONAL', 'BANK', 'EMERGENCY_CONTACTS']);
  joinSpace(people.prehire, sentFile.space.id);
  submitSpace(people.prehire, sentFile.space.id, {
    first_name_ar: 'ياسر',
    family_name_ar: 'التجريبي',
    first_name_en: 'Yasser',
    family_name_en: 'Altajribi',
    nationality: 'SAU',
    gender: 'MALE',
    birth_date: { gregorian: '1995-04-12', hijri: null, calendar_source: 'GREGORIAN' },
    mobile: '0500000000',
    iban: 'SA0380000000608010167519',
    emergency_contacts: [{ name: 'جهة اتصال تجريبية', relationship: 'SIBLING', phone: '0500000001', call_order: 1 }],
  });
  people.prehire.me = null;
  if (asNewHire) joinSpace(people.prehire, sentSpace.space.id);
  const custody = createCustodyDb({ people, withRequests: true });
  linkDamageFiles(custody, files);
  seedDamage(custody, people.employees[1]!.id);
  const discipline = createDisciplineDb({ people });
  seedDisciplineDemo(discipline, files);
  // The signed-in person reports; the request of a report is his.
  discipline.reporter = people.employees[0]!.id;
  seedReports(discipline, approvals, files);
  // A penalty in the run, with its record behind the amount (T-0278 S3).
  const penalty = discipline.violations.find((one) => one.deduction_status === 'DEDUCTED');
  if (penalty) payroll.history.sources.set(penalty.employee_id, [{ code: 'DISCIPLINARY_DEDUCTION', record_kind: 'VIOLATION', record_id: penalty.id, amount: penalty.effective_amount }]);
  const letters = createLettersDb({ people });
  seedOnBehalf(approvals, { loan: loans.loans[0]!, letter: letters.letters[1]! });
  runLoans.long.approval_request_id = seedApprovedLoanRequest(approvals, runLoans.long).id;
  const time = createTimeDb({ employees: people.employees, approvals, days: 75 });
  linkPolicyGroups(time.policies, (id) => {
    const group = people.groups.groups.find((candidate) => candidate.id === id);
    return group ? membersOf(people, group).map((member) => member.employee.id) : undefined;
  });
  seedShortAbsences(time);
  seedOvertimeRequests(time);
  seedOutsidePunches(time);
  const tripRequests = createTripRequestsDb({ trips: payroll.trips, employees: people.employees, approvals, today: people.today });
  seedTrips(tripRequests);
  const ticketRequests = createTicketRequestsDb({ tickets: payroll.tickets, employees: people.employees, approvals, today: people.today });
  seedTickets(ticketRequests);
  approvals.departmentHead = (subjectRef, requester) => departmentHeadFor(people, subjectRef, requester);
  linkGroupsToApprovals(people.groups, approvals);
  const tasks = createTasksDb({ people });
  seedAnswerTasks(tasks);
  const taskRules = createTaskRulesDb();
  linkTaskRules(taskRules, tasks, approvals);
  const companyTasks = createCompanyTasksDb(approvals);
  companyTasks.rules = taskRules;
  linkCompanyTasks(companyTasks, tasks);
  // Exit plans (T-0258 S1): a published default plan and a draft; one confirmed exit case whose settlement shows
  // the plan that ran and its tasks.
  const eos = createEosDb({ loans, custody });
  const exitPlans = createExitPlansDb({ people });
  const leaver = people.employees[5]!;
  // What they have beyond the contract (T-0280 S4a); the fifth employee has an allowance whose formula cannot be worked out.
  const transport = { code: 'TRANSPORT', name_ar: 'بدل مواصلات', name_en: 'Transportation', amount: 60_000, entered: 60_000 };
  eos.pay.set(leaver.id, [transport, { code: 'PHONE', name_ar: 'بدل الاتصال', name_en: 'Phone allowance', amount: 45_000, entered: 30_000 }]);
  eos.pay.set(people.employees[4]!.id, [transport, { code: 'PHONE', name_ar: 'بدل الاتصال', name_en: 'Phone allowance', amount: 30_000, entered: 30_000, formula_stopped: true }]);
  const leaverSettlement = addMockSettlement(eos, { employee_id: leaver.id, termination_type: 'RESIGNATION', last_working_day: people.today });
  const left = addDays(people.today, -10);
  Object.assign(confirmMockExit(exitPlans, taskRules, tasks, leaver.id, leaverSettlement.id, loans), { notice_date: left, resignation_submitted_on: left, last_working_day: people.today });
  // T-0290 W6: a resignation that is still a draft, with a notice that is too short.
  const exitCases = createExitCasesDb({ plans: exitPlans, eos, rules: taskRules, tasks, loans });
  exitCases.payGroupOf = (employeeId) => {
    const entity = people.employees.find(({ id }) => id === employeeId)?.legal_entity_id ?? MOCK_LEGAL_ENTITIES[0]!.id;
    const id = groupOfEmployee(payroll, employeeId, entity, people.today.slice(0, 7));
    const group = payGroupsOf(payroll).groups.find((one) => one.id === id);
    return group ? { id, name_ar: group.name_ar, name_en: group.name_en } : null;
  };
  const told = addDays(people.today, -2);
  addMockExitCase(exitCases, { employee_id: people.employees[8]!.id, initiated_by: 'EMPLOYEE', legal_reason: 'RESIGNATION', resignation_submitted_on: told, notice_date: told, last_working_day: addDays(people.today, 12), internal_reason: 'عرض عمل آخر', rehire_eligible: true });
  // T-0290 W7: one whose last day to pay has passed, and one opened by mistake.
  const since = addDays(people.today, -50);
  const overdue = addMockExitCase(exitCases, { employee_id: people.employees[11]!.id, initiated_by: 'EMPLOYER', legal_reason: 'EMPLOYER_WITH_NOTICE', notice_date: since, last_working_day: addDays(people.today, -20), rehire_eligible: false });
  confirmMockExitCase(exitCases, overdue);
  const mistake = addMockExitCase(exitCases, { employee_id: people.employees[12]!.id, initiated_by: 'EMPLOYEE', legal_reason: 'RESIGNATION', resignation_submitted_on: told, notice_date: told, last_working_day: addDays(people.today, 30) });
  Object.assign(mistake, { status: 'CANCELLED', cancel_reason: 'ENTERED_IN_ERROR', cancelled_at: new Date().toISOString(), version: 2 });
  // Its exit lines (T-0152 S2): he left 20 days before the end of his notice. A second case carries both the notice
  // pay and the Art. 77 compensation, which HR must confirm before sending.
  giveMockExit(eos, leaverSettlement, { initiated_by: 'EMPLOYEE', notice_owed_by: 'EMPLOYEE', required: 30, given: 10 });
  const unlawful = addMockSettlement(eos, { employee_id: people.employees[6]!.id, termination_type: 'ART_77_UNLAWFUL', last_working_day: people.today });
  giveMockExit(eos, unlawful, { initiated_by: 'EMPLOYER', notice_owed_by: 'EMPLOYER', required: 60, given: 15, compensation: { amount: Math.round((1_110_000 * unlawful.service_days) / (2 * 365)), basis: '15_DAYS_PER_YEAR', days: unlawful.service_days } });
  // 0181: an approved trip and tickets no run pays; HR takes them into the settlement.
  const trips = [{ trip_id: '9a000000-0000-4000-8000-000000000001', first_day: addDays(people.today, -12), last_day: addDays(people.today, -10), amount: 171_000 }];
  const tickets = [{ ticket_request_id: '9a000000-0000-4000-8000-000000000002', year: Number(people.today.slice(0, 4)), amount: 240_000 }];
  // T-0153: a leave nobody decided yet: the settlement is not sent before.
  eos.openLeaves = new Map([[unlawful.id, [{ id: '9a000000-0000-4000-8000-000000000003', leave_request_id: '9a000000-0000-4000-8000-000000000003', start_date: addDays(people.today, -3), end_date: people.today, days_x100: 400, held_x100: 400, moves_x100: -400, decided: false }]]]);
  eos.unpaid = new Map([[unlawful.id, { trips, tickets }]]);
  Object.assign(unlawful, { unpaid_trips: { count: 1, amount: 171_000, by_hand: 0, trips }, unpaid_tickets: { count: 1, amount: 240_000, by_hand: 0, tickets }, warnings: [...unlawful.warnings, 'BUSINESS_TRIPS_UNPAID', 'FLIGHT_TICKETS_UNPAID'] });
  // T-0290 W4: one that is confirmed and not paid two days after the last day to pay, and one that was rejected.
  const unpaid = addMockSettlement(eos, { employee_id: people.employees[2]!.id, termination_type: 'CONTRACT_END', last_working_day: addDays(people.today, -9) });
  giveMockExit(eos, unpaid, { initiated_by: 'EMPLOYER', notice_owed_by: null, required: 0, given: 0 });
  Object.assign(unpaid, { status: 'CONFIRMED', submitted_at: unpaid.created_at, confirmed_at: unpaid.created_at });
  const rejected = addMockSettlement(eos, { employee_id: people.employees[3]!.id, termination_type: 'RESIGNATION', last_working_day: people.today });
  rejected.approval_request_id = seedRejectedSettlement(approvals, rejected.id, 'رصيد الإجازة لا يطابق آخر كشف. راجعه ثم أرسل المخالصة من جديد.');
  // T-0290 S-G: what HR did by hand to the draft that came back: a lower leave balance pay with its reason, an addition, a deduction, a remark.
  eos.files = files;
  const hand = { created_at: rejected.created_at, created_by: null, version: 1, file_count: 0, unusable_file_count: 0 };
  eos.byHand.set(rejected.id, {
    entries: [
      { ...hand, id: 'b5000000-0000-4000-8000-0000000000d1', kind: 'ADDITION', code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 150_000, note: 'مكافأة إنجاز المشروع' },
      { ...hand, id: 'b5000000-0000-4000-8000-0000000000d2', kind: 'DEDUCTION', code: 'DED_READY_PENALTY', name_ar: 'جزاء', name_en: 'Penalty', amount: 20_000, note: null },
    ],
    remarks: [{ ...hand, id: 'b6000000-0000-4000-8000-0000000000d1', body: 'راجعنا رصيد الإجازة مع الموظف.' }],
    edits: [
      { part: 'LEAVE', amount: rejected.leave_encashment, calculated: rejected.leave_encashment, is_calculated: true, reason: null, by: null, at: rejected.created_at },
      { part: 'LEAVE', amount: rejected.leave_encashment - 100_000, calculated: rejected.leave_encashment, is_calculated: false, reason: 'أيام أخذها ولم تُسجّل بعد', by: null, at: rejected.created_at },
    ],
  });
  // Days of closed months that changed: one in the net, one left out, one whose overtime waits for an answer.
  eos.differences.set(rejected.id, [
    differenceLine(addDays(people.today, -52), { amount: 18_500 }),
    differenceLine(addDays(people.today, -47), { amount: 6_000, state: 'LEFT_OUT', choice: { choice: 'LEAVE_OUT', accepted_minutes: null, reason: 'صُرف له نقدًا الشهر الماضي', chosen_at: rejected.created_at, chosen_by: null } }),
    differenceLine(addDays(people.today, -45), { cause: 'PUNCH', state: 'OVERTIME_OPEN', amount: null, priced: 9_000, overtime_waiting_minutes: 90, overtime_offered_minutes: 60 }),
  ]);
  // The last salary: a month whose run was skipped, and the one he left in.
  const lastMonth = rejected.last_working_day.slice(0, 7);
  const before = addDays(`${lastMonth}-01`, -1);
  eos.salary.set(rejected.id, [
    salaryMonth(before.slice(0, 7), { state: 'SKIPPED', to: before, paid_days: 30, attendance: 'NOT_REVIEWED', attendance_to: null, lines: salaryMonth(lastMonth).lines.slice(0, 1), amount: 400_000 }),
    salaryMonth(lastMonth, { to: rejected.last_working_day, paid_days: Number(rejected.last_working_day.slice(8)), attendance_to: rejected.last_working_day, outside_amount: 12_000 }),
  ]);
  recalculateMockSettlement(eos, rejected);
  const draftOnly = (ownerId: string, action: string) => {
    const of = eos.settlements.find(({ id }) => [...(eos.byHand.get(id)?.entries ?? []), ...(eos.byHand.get(id)?.remarks ?? [])].some((one) => one.id === ownerId));
    if (!of) return { status: 404 as const };
    return action === 'open' || of.status === 'DRAFT' ? null : { status: 409 as const, field: 'status', code: 'NOT_DRAFT' };
  };
  files.modules.eos_settlement_entry = draftOnly;
  files.modules.eos_settlement_remark = draftOnly;
  const leave = createLeaveDb({ employees: people.employees, approvals, files, opensPapers: true });
  leave.types.find((type) => type.code === 'SICK')!.paper_after_days = 1;
  seedLeaveChanges(leave);
  const sheet = createSheetDb(time, { owner: true, seed: true });
  sheet.placeOf = (id) => people.job.places.get(id) ?? null;
  time.short.effect = (date) => ([...sheet.records].some(([key, record]) => record.confirmed && key.endsWith(`|${date.slice(0, 7)}`)) ? 'LATER_DIFFERENCE' : 'SHEET');
  // As a company that never touched the setting: the run follows the sheet that is confirmed on its own page.
  payroll.attendance = createAttendanceMock({
    source: 'CONFIRMED_SHEET',
    sheet: ({ legal_entity_id: entity, month }) => {
      const confirmed = sheet.records.get(`${entity}|${month}`)?.confirmed?.sheet;
      const by = people.employees.find(({ id }) => id === confirmed?.confirmed_by?.id) ?? null;
      return confirmed ? { version_no: confirmed.version_no ?? 1, confirmed_at: confirmed.confirmed_at!, confirmed_by: by, without_effect: confirmed.without_effect } : null;
    },
    overtime: new Map(people.employees.slice(1, 4).map(({ id }) => [id, 120])),
    sourceBefore: 'LIVE',
    sendsWithout: true,
    waitsFor: people.employees.slice(1, 2),
  });
  // Leave years (T-0252 S3): one written year end on the first employee's file, as the daily job writes it.
  const balanceYears = createBalanceYearDb({ employees: people.employees });
  if (people.employees[0]) balanceYears.lines.set(people.employees[0].id, [yearEndLine('2026-03-01', 34, 'CARRY_UP_TO', 30)]);
  // A colleague too: nobody corrects a year end of his own.
  if (people.employees[1]) balanceYears.lines.set(people.employees[1].id, [yearEndLine('2025-03-01', 12, 'CARRY_ALL'), yearEndLine('2026-03-01', 34, 'CARRY_UP_TO', 30)]);
  // Publishing the roster ends the attendance mock's waiting requests on days that lose their shift (T-0262 S3).
  const schedule = createScheduleDb({ people });
  // One employee keeps his overtime and nothing is deducted from him (T-0284): the sheet and the salary say what was found.
  const freed = people.employees[2];
  if (freed) {
    const from = `${addDays(`${time.today.slice(0, 7)}-01`, -1).slice(0, 7)}-01`;
    schedule.rules.push({ id: '5c4e0000-0000-4000-8000-0000000002f4', employee_id: freed.id, punch_exempt: false, deduction_exempt: true, ramadan_reduced: false, effective_from: from, effective_to: null, reason_code: 'SENIOR', reason_text: null });
    payroll.attendance.exempt.set(freed.id, { days: 3, absent_x100: 100, late_minutes: 35, early_leave_minutes: 0, short_minutes: 0, missing_punch_days: 1 });
  }
  time.deductionExempt = (id, date) => schedule.rules.some((rule) => rule.deduction_exempt && rule.employee_id === id && rule.effective_from <= date && (!rule.effective_to || date <= rule.effective_to));
  schedule.requests = {
    rows: () => [
      ...time.overtime.rows.map((row) => ({ kind: 'OVERTIME' as const, row })),
      ...time.short.rows.map((row) => ({ kind: 'SHORT_ABSENCE' as const, row })),
    ],
    cancelApproval: (id) => cancelByModuleMock(approvals, id),
  };
  // `localStorage['mock.groupRoles'] = '{"1": "RUN_EXECUTOR"}'` before the page opens: signed in as an employee who is a
  // payroll manager of the pay group of that legal entity, by its number in the list (T-0280 S1c).
  const groupRoles = (() => {
    try {
      const wanted = window.localStorage.getItem('mock.groupRoles');
      return wanted ? (JSON.parse(wanted) as Record<string, Schemas['GroupRole']>) : null;
    } catch {
      return null;
    }
  })();
  const manager: GroupManagerMock | null = groupRoles && {
    roles: new Map(Object.entries(groupRoles).map(([index, role]) => [defaultGroupOf(payroll, MOCK_LEGAL_ENTITIES[Number(index)]!.id).id, role])),
    refused: [],
    asked: 0,
    answer: null,
  };
  const users = createUsersDb({ members: approvals.members, roles: approvals.roles, me: MOCK_ME, meIsOwner: true, myCodes: null, now: () => new Date() });
  seedInvitations({ people, users });
  const handlers: RequestHandler[] = [
    ...(manager ? asGroupManager(payroll, manager, () => createPayrollHandlers(payroll)) : []),
    http.get('*/health', () => HttpResponse.json({ status: 'OK', version: 'mock' })),
    http.get('*/v1/auth/session', () =>
      HttpResponse.json({
        user_id: '33333333-3333-4333-8333-333333333333',
        tenant_id: '11111111-1111-4111-8111-111111111111',
        membership_id: '44444444-4444-4444-8444-444444444444',
        membership_kind: asNewHire ? 'PREHIRE' : 'MEMBER',
        expires_at: '2030-01-01T00:00:00Z',
        idle_expires_at: '2030-01-01T00:00:00Z',
        csrf_token: 'mock-csrf',
        ...(manager ? { permissions: ['payroll.payslip.read_own', 'leave.request.read', 'time.attendance.read', 'loans.loan.read'] } : {}),
        memberships: [
          {
            tenant_id: '11111111-1111-4111-8111-111111111111',
            tenant_name_ar: 'شركة تجريبية',
            tenant_name_en: 'Demo Co.',
            role_codes: asNewHire ? [] : manager ? ['employee'] : ['owner'],
            mfa_required: false,
          },
        ],
      }),
    ),
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    // Invitations and deactivate / reactivate (T-0093 part 3) on the approvals mock's users and roles (same arrays);
    // the signed-in owner may hand out every role, so no own effective-permissions answer is mocked.
    ...createUsersHandlers(users),
    ...createInvitationsHandlers({ people, users, writes: true, limited: false }),
    ...createLeaveHandlers(leave),
    // Annual entitlements per company and per employee (T-0252 S1).
    ...createEntitlementHandlers(createEntitlementDb({ employees: people.employees })),
    ...createBalanceYearHandlers(balanceYears),
    ...createScheduleHandlers(schedule),
    // Fences, location groups and own location policies (T-0242 S1).
    ...createPunchPlacesHandlers({ db: createPunchPlacesDb(), job: people.job, policies: time.policies, employees: () => people.employees }),
    ...createTimeHandlers(time),
    ...createSheetHandlers(sheet),
    ...createSheetBoardHandlers(sheet),
    ...createTodayHandlers(),
    ...createSickReviewHandlers(payroll),
    ...createLateLeaveHandlers(payroll),
    ...createTripRequestHandlers(tripRequests),
    ...createTicketRequestHandlers(ticketRequests),
    ...createPayrollHandlers(payroll),
    ...createLoansHandlers(loans),
    ...createEosHandlers(eos),
    // The settings of settlements and the formulas of the pay groups (T-0290 W2, W3).
    ...createSettlementSettingsHandlers(createSettlementSettingsDb({ groups: () => payGroupsOf(payroll).groups })),
    ...createExitCasesHandlers(exitCases),
    ...createExitPlansHandlers(exitPlans),
    ...createCustodyHandlers(custody),
    ...createDisciplineHandlers(discipline),
    ...createLettersHandlers(letters),
    ...createMeHandlers(createMeDb({ people, custody, letters, discipline })),
    ...createMePunchHandlers(createMePunchDb()),
    ...createNotificationsHandlers(createNotificationsDb([...consentNotifications(consents, people.employees[4]!), ...sampleNotifications()])),
    // Notices by e-mail (T-0173 S4/S5): a saved, tested company server; the test mail is answered at once;
    // a mail log with one mail of each outcome.
    ...createEmailHandlers(configuredEmailDb(demoEmailLog())),
    ...createCompanyTasksHandlers(companyTasks),
    ...createTaskRulesHandlers(taskRules),
    ...createTasksHandlers(tasks),
    ...createReportsHandlers(createReportsDb({ people, payroll })),
    ...createFilesHandlers(files),
    ...createSettingsHandlers({ loans, payItems: payroll.payItems }),
  ];
  return createMockApiClient(handlers, { baseUrl });
}
