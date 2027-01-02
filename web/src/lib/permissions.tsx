import { createContext, type ReactNode, useContext } from 'react';

/**
 * What the signed-in user may do, by permission code (`module.resource.action`, spec §2).
 *
 * UI HIDING IS CONVENIENCE ONLY (spec §6): the server checks every call and answers 403; screens
 * show the denied state on 403 whatever this says. Until identity (T-0093) exposes the caller's
 * permissions, nothing is known → every action is offered and the server decides.
 * Part B of T-0096 wires the real list.
 */
export interface Permissions {
  /** `false` only when the permission is KNOWN to be missing. */
  readonly can: (code: string) => boolean;
}

export const UNKNOWN_PERMISSIONS: Permissions = { can: () => true };

/** A known list of granted permission codes (tests; later the session's list). */
export function grantedPermissions(codes: Iterable<string>): Permissions {
  const granted = new Set(codes);
  return { can: (code) => granted.has(code) };
}

const PermissionsContext = createContext<Permissions>(UNKNOWN_PERMISSIONS);

export function PermissionsProvider({ value, children }: { value: Permissions; children: ReactNode }) {
  return <PermissionsContext.Provider value={value}>{children}</PermissionsContext.Provider>;
}

export function usePermissions(): Permissions {
  return useContext(PermissionsContext);
}

/** Permission codes used by the company admin screens (contract T-0092 operation descriptions). */
export const PERMISSION = {
  companyRead: 'platform.company.read',
  companyUpdate: 'platform.company.update',
  settingsRead: 'platform.settings.read',
  settingsUpdate: 'platform.settings.update',
  auditRead: 'platform.audit.read',
  // Roles and permissions (T-0145 contract).
  roleRead: 'platform.role.read',
  roleAssign: 'platform.role.assign',
  roleManage: 'platform.role.manage',
  userRead: 'platform.user.read',
  // People (T-0117 contract).
  employeeRead: 'people.employee.read',
  employeeWrite: 'people.employee.write',
  /** One whole bank account, payroll card or foreign account number of an employee; each call is audited (#818). */
  payrollDetailsReveal: 'people.payroll_details.reveal',
  /** Home address, private e-mail, emergency contacts and family (T-0200). Each opening is audited. */
  personalRead: 'people.personal.read',
  personalWrite: 'people.personal.write',
  // Approvals (T-0113 contract).
  approvalsUse: 'approvals.type.read',
  approvalsTypeManage: 'approvals.type.manage',
  approvalsSubmit: 'approvals.request.submit',
  approvalsSubmitOnBehalf: 'approvals.request.submit_on_behalf',
  /** Every request about a person in reach: the list, the reminder (T-0206). */
  approvalsRead: 'approvals.request.read',
  approvalsDelegateOwn: 'approvals.delegation.manage_own',
  // Leave (T-0118 contract).
  leaveRead: 'leave.request.read',
  leaveSubmit: 'leave.request.submit',
  leaveSubmitOnBehalf: 'leave.request.submit_on_behalf',
  leaveManage: 'leave.type.manage',
  /** Name and content of the papers of leave requests, often medical (T-0208). A manager does not hold it. */
  leavePaperOpen: 'leave.paper.open',
  // Time & attendance (T-0120 contract).
  timeAttendanceRead: 'time.attendance.read',
  timePunchManage: 'time.punch.manage',
  timeShiftManage: 'time.shift.manage',
  timeCorrectionSubmit: 'time.correction.submit',
  timeCorrectionSubmitOnBehalf: 'time.correction.submit_on_behalf',
  /** The kept coordinates of an exceptional self-punch (T-0242 S2): HR admin only, every read audited. */
  timePunchPositionRead: 'time.punch_position.read',
  /** An employee's punch phones, their release and the binding mode (T-0242 S3). */
  timeDeviceManage: 'time.device.manage',
  // Monthly attendance sheet (T-0149 contract).
  timeSheetReview: 'time.sheet.review',
  timeSheetManage: 'time.sheet.manage',
  timeSheetConfirm: 'time.sheet.confirm',
  // Shifts & roster (T-0144 contract).
  timeRosterRead: 'time.roster.read',
  timeRosterAssign: 'time.roster.assign',
  timeRosterPublish: 'time.roster.publish',
  timeRosterChangePast: 'time.roster.change_past',
  timeExemptionManage: 'time.exemption.manage',
  // Payroll (T-0121 contract).
  payrollRunRead: 'payroll.run.read',
  payrollRunManage: 'payroll.run.manage',
  /** Write the run's one-off entries: from the table, the list, a file or for many (T-0244 S3). */
  payrollRunEditAmounts: 'payroll.run.edit_amounts',
  payrollRunPayOutside: 'payroll.run.pay_outside',
  payrollRunLock: 'payroll.run.lock',
  payrollRunExport: 'payroll.run.export',
  /** Reopen a LOCKED run (T-0244 S2): no default role holds it. */
  payrollRunReopen: 'payroll.run.reopen',
  payrollComponentManage: 'payroll.component.manage',
  /** The payroll report and, with payrollRunRead, the salary handover sheet. */
  payrollReportRead: 'reports.payroll.read',
  // Business trips (T-0270).
  tripRead: 'payroll.trip.read',
  tripRequest: 'payroll.trip.request',
  tripRequestOnBehalf: 'payroll.trip.request_on_behalf',
  /** Cancel an approved trip of somebody else; one's own needs only `tripRequest`, and only before it begins. */
  tripManage: 'payroll.trip.manage',
  // Flight tickets (T-0297).
  ticketRead: 'payroll.ticket.read',
  ticketRequest: 'payroll.ticket.request',
  ticketRequestOnBehalf: 'payroll.ticket.request_on_behalf',
  /** Cancel an approved request of somebody else; one's own needs only `ticketRequest`. */
  ticketManage: 'payroll.ticket.manage',
  // End of service + loans (T-0122 DRAFT contract, card T-0122w).
  eosRead: 'eos.settlement.read',
  eosManage: 'eos.settlement.manage',
  /** The list of settlements as an Excel file (T-0290). */
  eosExport: 'eos.settlement.export',
  /** Add a version of the end-of-service rules (T-0290). */
  eosRuleManage: 'eos.rule.manage',
  /** Read exit cases; without it nothing of an exit is shown, not even the name of its plan (T-0258). */
  eosExitRead: 'eos.exit.read',
  /** Open an exit case (T-0152): ending in probation and not renewing open one (T-0211). */
  eosExitManage: 'eos.exit.manage',
  loansRead: 'loans.loan.read',
  loansRequest: 'loans.loan.request',
  loansRequestOnBehalf: 'loans.loan.request_on_behalf',
  loansManage: 'loans.loan.manage',
  /** Record the payout of an approved loan (T-0154). */
  loansDisburse: 'loans.loan.disburse',
  /** Forgive what is left of a loan (T-0279 S4). No ready role but the company owner holds it. */
  loansForgive: 'loans.loan.forgive',
  // Custody + discipline (T-0124 contract, migration 0022 catalog).
  custodyAssetRead: 'custody.asset.read',
  custodyAssetManage: 'custody.asset.manage',
  custodyAssignmentRead: 'custody.assignment.read',
  custodyAssignmentManage: 'custody.assignment.manage',
  /** Ask for an item, or to give one back, for oneself (T-0154). */
  custodyRequestSubmit: 'custody.request.submit',
  /** Open and decide damage and loss of items, never one's own (T-0154 B3). */
  custodyDamageManage: 'custody.damage.manage',
  disciplineRead: 'discipline.violation.read',
  disciplineRecord: 'discipline.violation.record',
  /** Report a violation of the team: it becomes one only after approval (T-0299). */
  disciplineReport: 'discipline.violation.report',
  /** Exempt an employee from a penalty, never oneself (T-0299). */
  disciplineExempt: 'discipline.violation.exempt',
  disciplineRuleManage: 'discipline.rule.manage',
  /** Answer employees' objections to penalties (T-0142, Labour Law Art. 72). */
  disciplineObjectionDecide: 'discipline.objection.decide',
  // HR letters (T-0123 contract, migration 0023 catalog).
  lettersRead: 'letters.letter.read',
  lettersRequest: 'letters.letter.request',
  lettersRequestOnBehalf: 'letters.letter.request_on_behalf',
  lettersRevoke: 'letters.letter.revoke',
  lettersTemplateRead: 'letters.template.read',
  lettersTemplateManage: 'letters.template.manage',
  // Tasks (T-0148 contract).
  taskRead: 'tasks.task.read',
  taskRuleManage: 'tasks.rule.manage',
} as const;
