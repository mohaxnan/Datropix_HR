import { type ComponentType, lazy, useEffect } from 'react';
import { LoadingState } from '@/components/states';
import { useSelfServiceOnly } from '@/lib/selfService';
import { PREHIRE_PATHS } from '@/modules/prehire/paths';
import { normalizePath } from './normalizePath';
import { navigate } from './router';

/**
 * The pages of the app shell, by path. A chunk of its own: App asks for it together with the session, and nothing in it
 * is needed before the session has answered, so a new page does not make the entry chunk larger.
 */

/** A page of `settingsPages.ts`: that file comes with the first of them, the page right after it. */
const settingsPage = (name: keyof (typeof import('./settingsPages'))['settingsPages']) =>
  lazy<ComponentType>(() => import('./settingsPages').then(({ settingsPages }) => settingsPages[name]()));

// Each module page is its own chunk (with its heavy deps, e.g. Motion), keeping the shell bundle small.
const SummaryAlias = lazy(() => import('@/modules/time/SummaryAlias').then((module) => ({ default: module.SummaryAlias })));
const TodayPage = lazy(() => import('@/modules/today/TodayPage').then((module) => ({ default: module.TodayPage })));
const NotFoundPage = lazy(() =>
  import('@/modules/home/NotFoundPage').then((module) => ({ default: module.NotFoundPage })),
);
const EmployeesPage = lazy(() =>
  import('@/modules/people/EmployeesPage').then((module) => ({ default: module.EmployeesPage })),
);
const EmployeeRoutePage = lazy(() =>
  import('@/modules/people/EmployeeRoutePage').then((module) => ({ default: module.EmployeeRoutePage })),
);
const DraftListPage = lazy(() =>
  import('@/modules/people/drafts/DraftListPage').then((module) => ({ default: module.DraftListPage })),
);
const InvitationsPage = lazy(() =>
  import('@/modules/people/invitations/InvitationsPage').then((module) => ({ default: module.InvitationsPage })),
);
const DraftRoutePage = lazy(() =>
  import('@/modules/people/drafts/DraftRoutePage').then((module) => ({ default: module.DraftRoutePage })),
);
const OrgChartPage = lazy(() =>
  import('@/modules/people/OrgChartPage').then((module) => ({ default: module.OrgChartPage })),
);
const StructurePage = lazy(() =>
  import('@/modules/people/structure/StructurePage').then((module) => ({ default: module.StructurePage })),
);
const PeopleChartPage = lazy(() =>
  import('@/modules/people/chart/PeopleChartPage').then((module) => ({ default: module.PeopleChartPage })),
);
const PositionsPage = lazy(() =>
  import('@/modules/people/PositionsPage').then((module) => ({ default: module.PositionsPage })),
);
const JobChangesPage = lazy(() =>
  import('@/modules/people/job/JobChangesPage').then((module) => ({ default: module.JobChangesPage })),
);
const PrehireFormPage = lazy(() =>
  import('@/modules/prehire/PrehireFormPage').then((module) => ({ default: module.PrehireFormPage })),
);
const ExpiringDocumentsPage = lazy(() =>
  import('@/modules/people/ExpiringDocumentsPage').then((module) => ({ default: module.ExpiringDocumentsPage })),
);
const ContractReviewsPage = lazy(() =>
  import('@/modules/people/reviews/ContractReviewsPage').then((module) => ({ default: module.ContractReviewsPage })),
);
const MyRequestsPage = lazy(() =>
  import('@/modules/approvals/MyRequestsPage').then((module) => ({ default: module.MyRequestsPage })),
);
const AllRequestsPage = lazy(() =>
  import('@/modules/approvals/AllRequestsPage').then((module) => ({ default: module.AllRequestsPage })),
);
const InboxPage = lazy(() => import('@/modules/approvals/InboxPage').then((module) => ({ default: module.InboxPage })));
const RequestRoutePage = lazy(() =>
  import('@/modules/approvals/ApprovalsRoutePages').then((module) => ({ default: module.RequestRoutePage })),
);
const MyLeavePage = lazy(() => import('@/modules/leave/MyLeavePage').then((module) => ({ default: module.MyLeavePage })));
const TeamCalendarPage = lazy(() =>
  import('@/modules/leave/TeamCalendarPage').then((module) => ({ default: module.TeamCalendarPage })),
);
const LeaveBalancesPage = lazy(() =>
  import('@/modules/leave/LeaveBalancesPage').then((module) => ({ default: module.LeaveBalancesPage })),
);
const DailyBoardPage = lazy(() =>
  import('@/modules/time/DailyBoardPage').then((module) => ({ default: module.DailyBoardPage })),
);
const AttendanceCalendarPage = lazy(() =>
  import('@/modules/time/AttendanceCalendarPage').then((module) => ({ default: module.AttendanceCalendarPage })),
);
const ShortAbsencesPage = lazy(() =>
  import('@/modules/time/ShortAbsencesPage').then((module) => ({ default: module.ShortAbsencesPage })),
);
const OvertimeRequestsPage = lazy(() =>
  import('@/modules/time/OvertimeRequestsPage').then((module) => ({ default: module.OvertimeRequestsPage })),
);
const PunchesPage = lazy(() => import('@/modules/time/PunchesPage').then((module) => ({ default: module.PunchesPage })));
const SheetPage = lazy(() => import('@/modules/time/sheet/SheetPage').then((module) => ({ default: module.SheetPage })));
const IssuesBoardPage = lazy(() =>
  import('@/modules/time/sheet/board/IssuesBoardPage').then((module) => ({ default: module.IssuesBoardPage })),
);
const RosterPage = lazy(() => import('@/modules/time/RosterPage').then((module) => ({ default: module.RosterPage })));
const MySchedulePage = lazy(() => import('@/modules/me/MySchedulePage').then((module) => ({ default: module.MySchedulePage })));
const PayrollRunsPage = lazy(() =>
  import('@/modules/payroll/PayrollRunsPage').then((module) => ({ default: module.PayrollRunsPage })),
);
const PayrollMonthPage = lazy(() =>
  import('@/modules/payroll/MonthPage').then((module) => ({ default: module.MonthPage })),
);
const PayrollCorrectionsPage = lazy(() =>
  import('@/modules/payroll/CorrectionsPage').then((module) => ({ default: module.CorrectionsPage })),
);
const PayrollRoutePage = lazy(() =>
  import('@/modules/payroll/PayrollRoutePage').then((module) => ({ default: module.PayrollRoutePage })),
);
const EosSettlementsPage = lazy(() =>
  import('@/modules/eos/EosSettlementsPage').then((module) => ({ default: module.EosSettlementsPage })),
);
const EosCalculatorPage = lazy(() =>
  import('@/modules/eos/EosCalculatorPage').then((module) => ({ default: module.EosCalculatorPage })),
);
const SettlementSheetsPage = lazy(() => import('@/modules/eos/attendance/SheetsPage').then((module) => ({ default: module.SheetsPage })));
const ExitCasesPage = lazy(() => import('@/modules/eos/exit/ExitCasesPage').then((module) => ({ default: module.ExitCasesPage })));
const ExitRoutePage = lazy(() => import('@/modules/eos/exit/ExitRoutePage').then((module) => ({ default: module.ExitRoutePage })));
const EosRoutePage = lazy(() => import('@/modules/eos/EosRoutePage').then((module) => ({ default: module.EosRoutePage })));
const ReportsRoutePage = lazy(() =>
  import('@/modules/reports/ReportsRoutePage').then((module) => ({ default: module.ReportsRoutePage })),
);
const MyLoansPage = lazy(() => import('@/modules/loans/LoansPages').then((module) => ({ default: module.MyLoansPage })));
const MyTripsPage = lazy(() => import('@/modules/trips/TripsPages').then((module) => ({ default: module.MyTripsPage })));
const TripsPage = lazy(() => import('@/modules/trips/TripsPages').then((module) => ({ default: module.TripsPage })));
const MyTicketsPage = lazy(() => import('@/modules/tickets/TicketsPages').then((module) => ({ default: module.MyTicketsPage })));
const TicketsPage = lazy(() => import('@/modules/tickets/TicketsPages').then((module) => ({ default: module.TicketsPage })));
const MissingConsentPage = lazy(() => import('@/modules/loans/MissingConsent').then((module) => ({ default: module.MissingConsentPage })));
const UnderpaidSickPage = lazy(() =>
  import('@/modules/payroll/UnderpaidSickLeave').then((module) => ({ default: module.UnderpaidSickPage })),
);
const LateLeavePage = lazy(() => import('@/modules/payroll/lateLeave/LateLeavePage').then((module) => ({ default: module.LateLeavePage })));
const OpenDifferencesPage = lazy(() =>
  import('@/modules/payroll/waiting/OpenDifferences').then((module) => ({ default: module.OpenDifferencesPage })),
);
const OpenSalariesPage = lazy(() =>
  import('@/modules/payroll/waiting/OpenSalaries').then((module) => ({ default: module.OpenSalariesPage })),
);
const TransfersRoutePage = lazy(() => import('@/modules/payroll/payments/transfers/TransfersPage').then((module) => ({ default: module.TransfersRoutePage })));
const LoansPage = lazy(() => import('@/modules/loans/LoansPages').then((module) => ({ default: module.LoansPage })));
const LoanRoutePage = lazy(() => import('@/modules/loans/LoanPage').then((module) => ({ default: module.LoanRoutePage })));
const AssetsPage = lazy(() => import('@/modules/custody/AssetsPage').then((module) => ({ default: module.AssetsPage })));
const MyCustodyPage = lazy(() =>
  import('@/modules/custody/MyCustodyPage').then((module) => ({ default: module.MyCustodyPage })),
);
const CustodyAssetRoutePage = lazy(() => import('@/modules/custody/AssetPage').then((module) => ({ default: module.AssetRoutePage })));
const AssignmentsPage = lazy(() => import('@/modules/custody/AssignmentsPage').then((module) => ({ default: module.AssignmentsPage })));
const DamageCasesPage = lazy(() => import('@/modules/custody/DamageCasesPage').then((module) => ({ default: module.DamageCasesPage })));
const DamageCaseRoutePage = lazy(() =>
  import('@/modules/custody/DamageCasePage').then((module) => ({ default: module.DamageCaseRoutePage })),
);
const CustodyRequestsPage = lazy(() =>
  import('@/modules/custody/RequestsPage').then((module) => ({ default: module.CustodyRequestsPage })),
);
const ViolationsPage = lazy(() =>
  import('@/modules/discipline/ViolationsPages').then((module) => ({ default: module.ViolationsPage })),
);
const ViolationRoutePage = lazy(() =>
  import('@/modules/discipline/ViolationsPages').then((module) => ({ default: module.ViolationRoutePage })),
);
const ViolationReportsPage = lazy(() =>
  import('@/modules/discipline/ReportPages').then((module) => ({ default: module.ReportsPage })),
);
const ViolationReportRoutePage = lazy(() =>
  import('@/modules/discipline/ReportPages').then((module) => ({ default: module.ReportRoutePage })),
);
const ObjectionsPage = lazy(() =>
  import('@/modules/discipline/ObjectionsPage').then((module) => ({ default: module.ObjectionsPage })),
);
const MyViolationRoutePage = lazy(() =>
  import('@/modules/me/MyViolationPage').then((module) => ({ default: module.MyViolationRoutePage })),
);
const MyLettersPage = lazy(() =>
  import('@/modules/letters/LettersPages').then((module) => ({ default: module.MyLettersPage })),
);
const LettersPage = lazy(() => import('@/modules/letters/LettersPages').then((module) => ({ default: module.LettersPage })));
const NotificationsPage = lazy(() =>
  import('@/modules/notifications/NotificationsPage').then((module) => ({ default: module.NotificationsPage })),
);
const MyEmailPage = lazy(() => import('@/modules/notifications/MyEmailPage').then((module) => ({ default: module.MyEmailPage })));
const MyHomePage = lazy(() => import('@/modules/me/MyHomePage').then((module) => ({ default: module.MyHomePage })));
const MyPayslipsPage = lazy(() =>
  import('@/modules/me/MyPayslipsPage').then((module) => ({ default: module.MyPayslipsPage })),
);
const MyViolationsPage = lazy(() =>
  import('@/modules/me/MyViolationsPage').then((module) => ({ default: module.MyViolationsPage })),
);
const MyAccessPage = lazy(() => import('@/modules/roles/UserAccessPage').then((module) => ({ default: module.MyAccessPage })));
const TasksPage = lazy(() => import('@/modules/tasks/TasksPage').then((module) => ({ default: module.TasksPage })));
const TaskRoutePage = lazy(() =>
  import('@/modules/tasks/TaskRoutePage').then((module) => ({ default: module.TaskRoutePage })),
);

// Settings, catalogues and access: a few people open them now and then, so what they need to load is a file of its own.
const CompanyPage = settingsPage('CompanyPage');
const SettingsHubPage = settingsPage('SettingsHubPage');
const SettingsRoutePage = settingsPage('SettingsRoutePage');
const AuditPage = settingsPage('AuditPage');
const StructureGapPage = settingsPage('StructureGapPage');
const FieldsPage = settingsPage('FieldsPage');
const GroupsPage = settingsPage('GroupsPage');
const GroupRoutePage = settingsPage('GroupRoutePage');
const WorkLocationsPage = settingsPage('WorkLocationsPage');
const BusinessUnitsPage = settingsPage('BusinessUnitsPage');
const GradesPage = settingsPage('GradesPage');
const AreasPage = settingsPage('AreasPage');
const FileUpdatePage = settingsPage('FileUpdatePage');
const JisrImportPage = settingsPage('JisrImportPage');
const RequestTypesPage = settingsPage('RequestTypesPage');
const RequestTypeRoutePage = settingsPage('RequestTypeRoutePage');
const LeaveAdminPage = settingsPage('LeaveAdminPage');
const PatternsPage = settingsPage('PatternsPage');
const PatternEditorRoutePage = settingsPage('PatternEditorRoutePage');
const SpecialCasesPage = settingsPage('SpecialCasesPage');
const PoliciesPage = settingsPage('PoliciesPage');
const PunchPlacesPage = settingsPage('PunchPlacesPage');
const EntryNamesPage = settingsPage('EntryNamesPage');
const PayGroupsPage = settingsPage('PayGroupsPage');
const GroupSettingsPage = settingsPage('GroupSettingsPage');
const PayCalculationSettingsPage = settingsPage('PayCalculationSettingsPage');
const CustodyTypesPage = settingsPage('CustodyTypesPage');
const ViolationTypesPage = settingsPage('ViolationTypesPage');
const LetterTemplatesPage = settingsPage('LetterTemplatesPage');
const AlertSettingsPage = settingsPage('AlertSettingsPage');
const EmailSettingsPage = settingsPage('EmailSettingsPage');
const EmailLogPage = settingsPage('EmailLogPage');
const RolesPage = settingsPage('RolesPage');
const RolesRoutePage = settingsPage('RolesRoutePage');
const UserAccessRoutePage = settingsPage('UserAccessRoutePage');
const UsersPage = settingsPage('UsersPage');
const RulesPage = settingsPage('RulesPage');
const CompanyTasksPage = settingsPage('CompanyTasksPage');
const ExitPlansPage = settingsPage('ExitPlansPage');

/** Path → page. Admin pages: ux/02-company-admin.md (users + roles come with T-0096 part B). */
/**
 * `/`: a self-service-only user (role `employee`) lands on his own home; everyone else on the Today
 * board. Convenience only — the server answers each call for the caller's own scope.
 */
function HomePage() {
  return useSelfServiceOnly() ? <MyHomePage /> : <TodayPage />;
}

/** `/settings` (a guessable short address) → the settings hub. */
function SettingsAlias() {
  useEffect(() => navigate('/admin/settings', { replace: true }), []);
  return <LoadingState />;
}

export const ROUTES: Readonly<Record<string, ComponentType>> = {
  '/': HomePage,
  '/me': MyHomePage,
  '/me/payslips': MyPayslipsPage,
  '/me/violations': MyViolationsPage,
  '/me/schedule': MySchedulePage,
  '/admin/company': CompanyPage,
  '/admin/settings': SettingsHubPage,
  '/settings': SettingsAlias,
  '/admin/audit': AuditPage,
  '/people/employees': EmployeesPage,
  '/people/employee-drafts': DraftListPage,
  '/people/invitations': InvitationsPage,
  '/people/org': OrgChartPage,
  '/people/structure': StructurePage,
  '/people/structure/gaps': StructureGapPage,
  '/people/chart': PeopleChartPage,
  '/people/positions': PositionsPage,
  '/people/job-changes': JobChangesPage,
  '/people/work-locations': WorkLocationsPage,
  '/people/business-units': BusinessUnitsPage,
  '/people/grades': GradesPage,
  '/people/areas': AreasPage,
  '/people/fields': FieldsPage,
  [PREHIRE_PATHS.form]: PrehireFormPage,
  '/people/groups': GroupsPage,
  '/people/expiring-documents': ExpiringDocumentsPage,
  '/people/contract-reviews': ContractReviewsPage,
  '/people/import': JisrImportPage,
  '/people/file-update': FileUpdatePage,
  '/requests': MyRequestsPage,
  '/approvals': InboxPage,
  '/all-requests': AllRequestsPage,
  '/admin/request-types': RequestTypesPage,
  '/leave': MyLeavePage,
  '/leave/mine': MyLeavePage,
  '/leave/calendar': TeamCalendarPage,
  '/leave/balances': LeaveBalancesPage,
  '/admin/leave': LeaveAdminPage,
  '/time': AttendanceCalendarPage,
  '/time/attendance': AttendanceCalendarPage,
  '/time/board': DailyBoardPage,
  '/time/punches': PunchesPage,
  '/time/short-absences': ShortAbsencesPage,
  '/time/overtime-requests': OvertimeRequestsPage,
  '/time/sheet': SheetPage,
  '/time/issues': IssuesBoardPage,
  '/time/summary': SummaryAlias,
  '/time/roster': RosterPage,
  '/admin/time': PatternsPage,
  '/admin/time/patterns': PatternsPage,
  '/admin/time/special-cases': SpecialCasesPage,
  '/admin/time/policies': PoliciesPage,
  '/admin/time/punch-places': PunchPlacesPage,
  '/payroll': PayrollRunsPage,
  '/payroll/runs': PayrollRunsPage,
  '/payroll/month': PayrollMonthPage,
  '/payroll/corrections': PayrollCorrectionsPage,
  '/payroll/names': EntryNamesPage,
  '/payroll/pay-groups': PayGroupsPage,
  '/payroll/calculation-settings': PayCalculationSettingsPage,
  '/payroll/underpaid-sick-leave': UnderpaidSickPage,
  '/payroll/open-differences': OpenDifferencesPage,
  '/payroll/late-unpaid-leave': LateLeavePage,
  '/payroll/open-payments': OpenSalariesPage,
  '/payroll/transfers': TransfersRoutePage,
  '/eos': EosSettlementsPage,
  '/eos/settlements': EosSettlementsPage,
  '/eos/new': EosCalculatorPage,
  '/eos/settlement-sheets': SettlementSheetsPage,
  '/eos/exits': ExitCasesPage,
  '/reports': ReportsRoutePage,
  '/loans': MyLoansPage,
  '/loans/mine': MyLoansPage,
  '/loans/manage': LoansPage,
  '/loans/missing-consent': MissingConsentPage,
  '/trips/mine': MyTripsPage,
  '/trips/manage': TripsPage,
  '/tickets/mine': MyTicketsPage,
  '/tickets/manage': TicketsPage,
  '/custody': AssetsPage,
  '/custody/assets': AssetsPage,
  '/custody/assignments': AssignmentsPage,
  '/custody/types': CustodyTypesPage,
  '/custody/requests': CustodyRequestsPage,
  '/custody/damage-cases': DamageCasesPage,
  '/custody/mine': MyCustodyPage,
  '/discipline': ViolationsPage,
  '/discipline/violations': ViolationsPage,
  '/discipline/reports': ViolationReportsPage,
  '/discipline/table': ViolationTypesPage,
  '/discipline/objections': ObjectionsPage,
  '/letters': MyLettersPage,
  '/letters/mine': MyLettersPage,
  '/letters/manage': LettersPage,
  '/admin/letter-templates': LetterTemplatesPage,
  '/notifications': NotificationsPage,
  '/admin/alerts': AlertSettingsPage,
  '/admin/email': EmailSettingsPage,
  '/admin/email/log': EmailLogPage,
  '/me/email': MyEmailPage,
  '/admin/roles': RolesPage,
  '/admin/users': UsersPage,
  '/me/access': MyAccessPage,
  '/tasks': TasksPage,
  '/tasks/rules': RulesPage,
  '/tasks/company': CompanyTasksPage,
  '/tasks/exit-plans': ExitPlansPage,
};

/** Keeps its form while the first save turns `…/new` into `…/<id>` (T-0210): it starts anew by itself. */
const DRAFTS_PREFIX = '/people/employee-drafts/';

/** Pages with an id in the path: the page reads it from the path itself. */
const PREFIX_ROUTES: ReadonlyArray<{ prefix: string; page: ComponentType }> = [
  { prefix: '/people/employees/', page: EmployeeRoutePage },
  { prefix: DRAFTS_PREFIX, page: DraftRoutePage },
  { prefix: '/people/groups/', page: GroupRoutePage },
  { prefix: '/requests/', page: RequestRoutePage },
  { prefix: '/admin/request-types/', page: RequestTypeRoutePage },
  { prefix: '/payroll/runs/', page: PayrollRoutePage },
  { prefix: '/payroll/transfers/', page: TransfersRoutePage },
  { prefix: '/payroll/pay-groups/', page: GroupSettingsPage },
  { prefix: '/eos/settlements/', page: EosRoutePage },
  { prefix: '/eos/exits/', page: ExitRoutePage },
  { prefix: '/reports/', page: ReportsRoutePage },
  { prefix: '/loans/', page: LoanRoutePage },
  { prefix: '/custody/assets/', page: CustodyAssetRoutePage },
  { prefix: '/custody/damage-cases/', page: DamageCaseRoutePage },
  { prefix: '/discipline/violations/', page: ViolationRoutePage },
  { prefix: '/discipline/reports/', page: ViolationReportRoutePage },
  { prefix: '/admin/settings/', page: SettingsRoutePage },
  { prefix: '/admin/roles/', page: RolesRoutePage },
  { prefix: '/admin/users/', page: UserAccessRoutePage },
  { prefix: '/me/violations/', page: MyViolationRoutePage },
  { prefix: '/admin/time/patterns/', page: PatternEditorRoutePage },
  { prefix: '/tasks/', page: TaskRoutePage },
];

/** A trailing slash reaches the same page (`/admin/company/` → `/admin/company`). */
export function routeFor(pathname: string): ComponentType {
  const path = normalizePath(pathname);
  return ROUTES[path] ?? PREFIX_ROUTES.find(({ prefix }) => path.startsWith(prefix))?.page ?? NotFoundPage;
}

/** The page of a path. `key`: a new page starts with fresh state. */
export function RoutedPage({ pathname }: { pathname: string }) {
  const Page = routeFor(pathname);
  return <Page key={pathname.startsWith(DRAFTS_PREFIX) ? DRAFTS_PREFIX : pathname} />;
}
