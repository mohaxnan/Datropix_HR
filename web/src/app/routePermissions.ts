import { PERMISSION } from '@/lib/permissions';

/**
 * What each menu route needs (T-0141, UAT L6): the page is listed in the menu when the user holds AT LEAST
 * ONE of these codes (a team scope counts — the server narrows the rows). A route missing here needs
 * nothing (the employee's own screens, the inbox). Read from the permission checks of each page's main
 * read call (contracts/openapi.yaml operation descriptions, backend `access::catalog`).
 *
 * MENU ONLY: hiding is convenience. A deep link still opens the page, and the server's 403 shows the
 * denied state. While the codes are unknown (older server, no session list), every route is listed.
 */
export const ROUTE_PERMISSIONS: Readonly<Record<string, readonly string[]>> = {
  // People
  '/people/employees': [PERMISSION.employeeRead],
  '/people/file-update': [PERMISSION.employeeWrite, PERMISSION.personalWrite],
  '/people/invitations': [PERMISSION.employeeRead],
  '/people/org': [PERMISSION.employeeRead],
  '/people/structure': [PERMISSION.employeeRead],
  '/people/chart': [PERMISSION.employeeRead],
  '/people/positions': [PERMISSION.employeeRead],
  '/people/job-changes': [PERMISSION.employeeRead],
  '/people/work-locations': [PERMISSION.employeeRead],
  '/people/business-units': [PERMISSION.employeeRead],
  '/people/grades': [PERMISSION.employeeRead],
  '/people/areas': [PERMISSION.employeeRead],
  '/people/fields': [PERMISSION.employeeRead],
  '/people/prehire-form': [PERMISSION.employeeRead],
  '/people/groups': [PERMISSION.employeeRead],
  '/people/expiring-documents': [PERMISSION.employeeRead],
  '/people/contract-reviews': [PERMISSION.employeeRead],
  '/custody/assets': [PERMISSION.custodyAssetRead],
  '/custody/assignments': [PERMISSION.custodyAssignmentManage],
  '/custody/types': [PERMISSION.custodyAssetManage],
  '/custody/requests': [PERMISSION.custodyAssignmentManage],
  '/custody/damage-cases': [PERMISSION.custodyDamageManage],
  '/discipline/violations': [PERMISSION.disciplineRead],
  '/discipline/reports': [PERMISSION.disciplineReport, PERMISSION.disciplineRecord],
  '/discipline/objections': [PERMISSION.disciplineObjectionDecide],
  '/letters/manage': [PERMISSION.lettersRevoke, PERMISSION.lettersRequestOnBehalf],
  // Requests
  '/all-requests': [PERMISSION.approvalsRead],
  // Leave
  '/leave/calendar': [PERMISSION.leaveRead],
  '/leave/balances': [PERMISSION.leaveRead],
  // Time
  '/time/board': [PERMISSION.timeAttendanceRead],
  '/time/punches': [PERMISSION.timePunchManage],
  '/time/sheet': [PERMISSION.timeAttendanceRead],
  '/time/issues': [PERMISSION.timeAttendanceRead],
  // Payroll
  '/payroll/month': [PERMISSION.payrollRunRead],
  '/payroll/runs': [PERMISSION.payrollRunRead],
  '/payroll/corrections': [PERMISSION.payrollRunRead],
  '/payroll/names': [PERMISSION.payrollRunManage],
  '/payroll/pay-groups': [PERMISSION.payrollRunRead],
  '/payroll/calculation-settings': [PERMISSION.payrollRunRead],
  '/trips/manage': [PERMISSION.tripManage, PERMISSION.tripRequestOnBehalf],
  '/tickets/manage': [PERMISSION.ticketManage, PERMISSION.ticketRequestOnBehalf],
  '/loans/manage': [PERMISSION.loansManage, PERMISSION.loansDisburse, PERMISSION.loansForgive, PERMISSION.loansRequestOnBehalf],
  '/eos/settlements': [PERMISSION.eosRead],
  '/eos/settlement-sheets': [PERMISSION.eosRead, PERMISSION.timeSheetConfirm],
  '/eos/exits': [PERMISSION.eosExitRead],
  // Reports: any one report
  '/reports': [
    'reports.headcount.read',
    'reports.attendance.read',
    'reports.leave.read',
    'reports.payroll.read',
    'reports.documents.read',
    'reports.eos.read',
    'reports.loans.read',
    'reports.discipline.read',
  ],
  // Company admin
  '/admin/company': [PERMISSION.companyRead],
  // The settings hub (T-0146): listed for holders of an admin code (a section's change code or a platform
  // read). Plain codes here (shell bundle); a test checks it equals `HUB_MENU_CODES` of settingsSections.
  '/admin/settings': [
    'platform.company.update',
    'people.employee.write',
    'platform.settings.update',
    'time.shift.manage',
    'leave.type.manage',
    'payroll.component.manage',
    'loans.loan.manage',
    'eos.rule.manage',
    'approvals.type.manage',
    'discipline.rule.manage',
    'letters.template.manage',
    'custody.asset.manage',
    'tasks.rule.manage',
    'platform.role.manage',
    'platform.role.assign',
    'platform.company.read',
    'platform.settings.read',
    'platform.role.read',
    'platform.user.read',
    'platform.audit.read',
  ],
  '/admin/roles': [PERMISSION.roleRead],
  '/admin/request-types': [PERMISSION.approvalsTypeManage],
  '/admin/leave': [PERMISSION.leaveManage],
  '/admin/time': [PERMISSION.timeShiftManage],
  '/discipline/table': [PERMISSION.disciplineRuleManage],
  '/admin/letter-templates': [PERMISSION.lettersTemplateManage],
  '/admin/alerts': [PERMISSION.settingsRead],
  '/admin/audit': [PERMISSION.auditRead],
};

/** True when the menu may list `route` for someone whose `can` answers per code. */
export function mayListRoute(route: string, can: (code: string) => boolean): boolean {
  const needs = ROUTE_PERMISSIONS[route];  return !needs || needs.length === 0 || needs.some((code) => can(code));
}
