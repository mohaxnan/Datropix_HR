import { type ComponentType, Suspense, lazy, useEffect } from 'react';
import { LoadingState } from '@/components/states';
import { useSelfServiceOnly } from '@/lib/selfService';
import { RequireSession } from '@/modules/auth/RequireSession';
import { AUTH_PATHS, isAuthPath, isInvitePath } from '@/modules/auth/returnTo';
import { SessionProvider, useSession } from '@/modules/auth/session';
import { MyPermissionsProvider } from '@/lib/myPermissions';
import { PayGroupRolesProvider } from '@/lib/payGroupRoles';
import { isPublicPath } from '@/modules/letters/paths';
import { PREHIRE_PATHS, isSpacePath } from '@/modules/prehire/paths';
import { AppShell } from './layout/AppShell';
import { navigate, usePathname } from './router';

// Each module page is its own chunk (with its heavy deps, e.g. Motion), keeping the shell bundle small.
const SummaryAlias = lazy(() => import('@/modules/time/SummaryAlias').then((module) => ({ default: module.SummaryAlias })));
const TodayPage = lazy(() => import('@/modules/today/TodayPage').then((module) => ({ default: module.TodayPage })));
const CompanyPage = lazy(() =>
  import('@/modules/company/CompanyPage').then((module) => ({ default: module.CompanyPage })),
);
const SettingsHubPage = lazy(() =>
  import('@/modules/settings/SettingsHubPage').then((module) => ({ default: module.SettingsHubPage })),
);
const SettingsRoutePage = lazy(() =>
  import('@/modules/settings/SettingsRoutePage').then((module) => ({ default: module.SettingsRoutePage })),
);
const AuditPage = lazy(() => import('@/modules/audit/AuditPage').then((module) => ({ default: module.AuditPage })));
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
const DraftRoutePage = lazy(() =>
  import('@/modules/people/drafts/DraftRoutePage').then((module) => ({ default: module.DraftRoutePage })),
);
const OrgChartPage = lazy(() =>
  import('@/modules/people/OrgChartPage').then((module) => ({ default: module.OrgChartPage })),
);
const StructurePage = lazy(() =>
  import('@/modules/people/structure/StructurePage').then((module) => ({ default: module.StructurePage })),
);
const StructureGapPage = lazy(() =>
  import('@/modules/people/structure/StructureGapPage').then((module) => ({ default: module.StructureGapPage })),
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
const FieldsPage = lazy(() => import('@/modules/people/fields/FieldsPage').then((module) => ({ default: module.FieldsPage })));
const GroupsPage = lazy(() => import('@/modules/people/groups/GroupsPage').then((module) => ({ default: module.GroupsPage })));
const GroupRoutePage = lazy(() =>
  import('@/modules/people/groups/GroupEditorPage').then((module) => ({ default: module.GroupRoutePage })),
);
const WorkLocationsPage = lazy(() =>
  import('@/modules/people/job/WorkLocationsPage').then((module) => ({ default: module.WorkLocationsPage })),
);
const BusinessUnitsPage = lazy(() =>
  import('@/modules/people/catalogues/BusinessUnitsPage').then((module) => ({ default: module.BusinessUnitsPage })),
);
const GradesPage = lazy(() => import('@/modules/people/catalogues/GradesPage').then((module) => ({ default: module.GradesPage })));
const PrehireFormPage = lazy(() =>
  import('@/modules/prehire/PrehireFormPage').then((module) => ({ default: module.PrehireFormPage })),
);
// Only a pre-hire session uses this frame: kept out of the start-up JS (bundle budget, T-0134).
const PrehireShell = lazy(() => import('@/modules/prehire/PrehireShell').then((module) => ({ default: module.PrehireShell })));
const PrehireSpacePage = lazy(() =>
  import('@/modules/prehire/PrehireSpacePage').then((module) => ({ default: module.PrehireSpacePage })),
);
const AreasPage = lazy(() => import('@/modules/people/catalogues/AreasPage').then((module) => ({ default: module.AreasPage })));
const ExpiringDocumentsPage = lazy(() =>
  import('@/modules/people/ExpiringDocumentsPage').then((module) => ({ default: module.ExpiringDocumentsPage })),
);
const ContractReviewsPage = lazy(() =>
  import('@/modules/people/reviews/ContractReviewsPage').then((module) => ({ default: module.ContractReviewsPage })),
);
const FileUpdatePage = lazy(() =>
  import('@/modules/people/fileUpdate/FileUpdatePage').then((module) => ({ default: module.FileUpdatePage })),
);
const JisrImportPage = lazy(() =>
  import('@/modules/people/JisrImportPage').then((module) => ({ default: module.JisrImportPage })),
);
const MyRequestsPage = lazy(() =>
  import('@/modules/approvals/MyRequestsPage').then((module) => ({ default: module.MyRequestsPage })),
);
const AllRequestsPage = lazy(() =>
  import('@/modules/approvals/AllRequestsPage').then((module) => ({ default: module.AllRequestsPage })),
);
const InboxPage = lazy(() => import('@/modules/approvals/InboxPage').then((module) => ({ default: module.InboxPage })));
const RequestTypesPage = lazy(() =>
  import('@/modules/approvals/RequestTypesPage').then((module) => ({ default: module.RequestTypesPage })),
);
const RequestRoutePage = lazy(() =>
  import('@/modules/approvals/ApprovalsRoutePages').then((module) => ({ default: module.RequestRoutePage })),
);
const RequestTypeRoutePage = lazy(() =>
  import('@/modules/approvals/ApprovalsRoutePages').then((module) => ({ default: module.RequestTypeRoutePage })),
);
const MyLeavePage = lazy(() => import('@/modules/leave/MyLeavePage').then((module) => ({ default: module.MyLeavePage })));
const TeamCalendarPage = lazy(() =>
  import('@/modules/leave/TeamCalendarPage').then((module) => ({ default: module.TeamCalendarPage })),
);
const LeaveBalancesPage = lazy(() =>
  import('@/modules/leave/LeaveBalancesPage').then((module) => ({ default: module.LeaveBalancesPage })),
);
const LeaveAdminPage = lazy(() =>
  import('@/modules/leave/LeaveAdminPage').then((module) => ({ default: module.LeaveAdminPage })),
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
const PatternsPage = lazy(() => import('@/modules/time/PatternsPage').then((module) => ({ default: module.PatternsPage })));
const PatternEditorRoutePage = lazy(() =>
  import('@/modules/time/PatternEditorPage').then((module) => ({ default: module.PatternEditorRoutePage })),
);
const RosterPage = lazy(() => import('@/modules/time/RosterPage').then((module) => ({ default: module.RosterPage })));
const SpecialCasesPage = lazy(() =>
  import('@/modules/time/SpecialCasesPage').then((module) => ({ default: module.SpecialCasesPage })),
);
const PoliciesPage = lazy(() => import('@/modules/time/policies/PoliciesPage').then((module) => ({ default: module.PoliciesPage })));
const PunchPlacesPage = lazy(() => import('@/modules/time/punchPlaces/PunchPlacesPage').then((module) => ({ default: module.PunchPlacesPage })));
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
const EntryNamesPage = lazy(() =>
  import('@/modules/payroll/EntryNamesPage').then((module) => ({ default: module.EntryNamesPage })),
);
const PayGroupsPage = lazy(() =>
  import('@/modules/payroll/payGroups/PayGroupsPage').then((module) => ({ default: module.PayGroupsPage })),
);
const GroupSettingsPage = lazy(() =>
  import('@/modules/payroll/payGroups/GroupSettingsPage').then((module) => ({ default: module.GroupSettingsPage })),
);
const PayCalculationSettingsPage = lazy(() =>
  import('@/modules/payroll/calcSettings/CalculationSettingsPage').then((module) => ({ default: module.CalculationSettingsPage })),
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
const ExitCasesPage = lazy(() => import('@/modules/eos/exit/ExitCasesPage').then((module) => ({ default: module.ExitCasesPage })));
const ExitRoutePage = lazy(() => import('@/modules/eos/exit/ExitRoutePage').then((module) => ({ default: module.ExitRoutePage })));
const EosRoutePage = lazy(() => import('@/modules/eos/EosRoutePage').then((module) => ({ default: module.EosRoutePage })));
const ReportsRoutePage = lazy(() =>
  import('@/modules/reports/ReportsRoutePage').then((module) => ({ default: module.ReportsRoutePage })),
);
const MyLoansPage = lazy(() => import('@/modules/loans/LoansPages').then((module) => ({ default: module.MyLoansPage })));
const MissingConsentPage = lazy(() => import('@/modules/loans/MissingConsent').then((module) => ({ default: module.MissingConsentPage })));
const UnderpaidSickPage = lazy(() =>
  import('@/modules/payroll/UnderpaidSickLeave').then((module) => ({ default: module.UnderpaidSickPage })),
);
const OpenDifferencesPage = lazy(() =>
  import('@/modules/payroll/waiting/OpenDifferences').then((module) => ({ default: module.OpenDifferencesPage })),
);
const OpenSalariesPage = lazy(() =>
  import('@/modules/payroll/waiting/OpenSalaries').then((module) => ({ default: module.OpenSalariesPage })),
);
const LoansPage = lazy(() => import('@/modules/loans/LoansPages').then((module) => ({ default: module.LoansPage })));
const LoanRoutePage = lazy(() => import('@/modules/loans/LoanPage').then((module) => ({ default: module.LoanRoutePage })));
const AssetsPage = lazy(() => import('@/modules/custody/AssetsPage').then((module) => ({ default: module.AssetsPage })));
const MyCustodyPage = lazy(() =>
  import('@/modules/custody/MyCustodyPage').then((module) => ({ default: module.MyCustodyPage })),
);
const CustodyAssetRoutePage = lazy(() => import('@/modules/custody/AssetPage').then((module) => ({ default: module.AssetRoutePage })));
const AssignmentsPage = lazy(() => import('@/modules/custody/AssignmentsPage').then((module) => ({ default: module.AssignmentsPage })));
const CustodyTypesPage = lazy(() => import('@/modules/custody/TypesPage').then((module) => ({ default: module.CustodyTypesPage })));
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
const ObjectionsPage = lazy(() =>
  import('@/modules/discipline/ObjectionsPage').then((module) => ({ default: module.ObjectionsPage })),
);
const MyViolationRoutePage = lazy(() =>
  import('@/modules/me/MyViolationPage').then((module) => ({ default: module.MyViolationRoutePage })),
);
const ViolationTypesPage = lazy(() =>
  import('@/modules/discipline/ViolationTypesPage').then((module) => ({ default: module.ViolationTypesPage })),
);
const MyLettersPage = lazy(() =>
  import('@/modules/letters/LettersPages').then((module) => ({ default: module.MyLettersPage })),
);
const LettersPage = lazy(() => import('@/modules/letters/LettersPages').then((module) => ({ default: module.LettersPage })));
const LetterTemplatesPage = lazy(() =>
  import('@/modules/letters/LetterTemplatesPage').then((module) => ({ default: module.LetterTemplatesPage })),
);
const VerifyLetterPage = lazy(() =>
  import('@/modules/letters/VerifyLetterPage').then((module) => ({ default: module.VerifyLetterPage })),
);
const NotificationsPage = lazy(() =>
  import('@/modules/notifications/NotificationsPage').then((module) => ({ default: module.NotificationsPage })),
);
const AlertSettingsPage = lazy(() =>
  import('@/modules/notifications/AlertSettingsPage').then((module) => ({ default: module.AlertSettingsPage })),
);
const EmailSettingsPage = lazy(() =>
  import('@/modules/notifications/EmailSettingsPage').then((module) => ({ default: module.EmailSettingsPage })),
);
const EmailLogPage = lazy(() => import('@/modules/notifications/EmailLogPage').then((module) => ({ default: module.EmailLogPage })));
const MyEmailPage = lazy(() => import('@/modules/notifications/MyEmailPage').then((module) => ({ default: module.MyEmailPage })));
const MyHomePage = lazy(() => import('@/modules/me/MyHomePage').then((module) => ({ default: module.MyHomePage })));
const MyPayslipsPage = lazy(() =>
  import('@/modules/me/MyPayslipsPage').then((module) => ({ default: module.MyPayslipsPage })),
);
const MyViolationsPage = lazy(() =>
  import('@/modules/me/MyViolationsPage').then((module) => ({ default: module.MyViolationsPage })),
);
const RolesPage = lazy(() => import('@/modules/roles/RolesPage').then((module) => ({ default: module.RolesPage })));
const RolesRoutePage = lazy(() =>
  import('@/modules/roles/RolesRoutePage').then((module) => ({ default: module.RolesRoutePage })),
);
const UserAccessRoutePage = lazy(() =>
  import('@/modules/roles/RolesRoutePage').then((module) => ({ default: module.UserAccessRoutePage })),
);
const UsersPage = lazy(() => import('@/modules/roles/users/UsersPage').then((module) => ({ default: module.UsersPage })));
const MyAccessPage = lazy(() => import('@/modules/roles/UserAccessPage').then((module) => ({ default: module.MyAccessPage })));
const TasksPage = lazy(() => import('@/modules/tasks/TasksPage').then((module) => ({ default: module.TasksPage })));
const RulesPage = lazy(() => import('@/modules/tasks/admin/RulesPage').then((module) => ({ default: module.RulesPage })));
const ExitPlansPage = lazy(() =>
  import('@/modules/tasks/exitPlans/ExitPlansPage').then((module) => ({ default: module.ExitPlansPage })),
);
const TaskRoutePage = lazy(() =>
  import('@/modules/tasks/TaskRoutePage').then((module) => ({ default: module.TaskRoutePage })),
);
const LoginPage = lazy(() => import('@/modules/auth/LoginPage').then((module) => ({ default: module.LoginPage })));
const CallbackPage = lazy(() =>
  import('@/modules/auth/CallbackPage').then((module) => ({ default: module.CallbackPage })),
);
const SignedOutPage = lazy(() =>
  import('@/modules/auth/SignedOutPage').then((module) => ({ default: module.SignedOutPage })),
);
const ChooseCompanyPage = lazy(() =>
  import('@/modules/auth/ChooseCompanyPage').then((module) => ({ default: module.ChooseCompanyPage })),
);
const AcceptInvitePage = lazy(() =>
  import('@/modules/auth/AcceptInvitePage').then((module) => ({ default: module.AcceptInvitePage })),
);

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
  '/payroll/open-payments': OpenSalariesPage,
  '/eos': EosSettlementsPage,
  '/eos/settlements': EosSettlementsPage,
  '/eos/new': EosCalculatorPage,
  '/eos/exits': ExitCasesPage,
  '/reports': ReportsRoutePage,
  '/loans': MyLoansPage,
  '/loans/mine': MyLoansPage,
  '/loans/manage': LoansPage,
  '/loans/missing-consent': MissingConsentPage,
  '/custody': AssetsPage,
  '/custody/assets': AssetsPage,
  '/custody/assignments': AssignmentsPage,
  '/custody/types': CustodyTypesPage,
  '/custody/requests': CustodyRequestsPage,
  '/custody/damage-cases': DamageCasesPage,
  '/custody/mine': MyCustodyPage,
  '/discipline': ViolationsPage,
  '/discipline/violations': ViolationsPage,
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
  { prefix: '/payroll/pay-groups/', page: GroupSettingsPage },
  { prefix: '/eos/settlements/', page: EosRoutePage },
  { prefix: '/eos/exits/', page: ExitRoutePage },
  { prefix: '/reports/', page: ReportsRoutePage },
  { prefix: '/loans/', page: LoanRoutePage },
  { prefix: '/custody/assets/', page: CustodyAssetRoutePage },
  { prefix: '/custody/damage-cases/', page: DamageCaseRoutePage },
  { prefix: '/discipline/violations/', page: ViolationRoutePage },
  { prefix: '/admin/settings/', page: SettingsRoutePage },
  { prefix: '/admin/roles/', page: RolesRoutePage },
  { prefix: '/admin/users/', page: UserAccessRoutePage },
  { prefix: '/me/violations/', page: MyViolationRoutePage },
  { prefix: '/admin/time/patterns/', page: PatternEditorRoutePage },
  { prefix: '/tasks/', page: TaskRoutePage },
];

/** Sign-in pages (T-0095): no app shell. `guarded` pages still need a session. */
export const AUTH_ROUTES: Readonly<Record<string, { page: ComponentType; guarded: boolean }>> = {
  [AUTH_PATHS.login]: { page: LoginPage, guarded: false },
  [AUTH_PATHS.callback]: { page: CallbackPage, guarded: false },
  [AUTH_PATHS.signedOut]: { page: SignedOutPage, guarded: false },
  [AUTH_PATHS.chooseCompany]: { page: ChooseCompanyPage, guarded: true },
};

function normalize(pathname: string): string {
  return pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname;
}

/** A trailing slash reaches the same page (`/admin/company/` → `/admin/company`). */
export function routeFor(pathname: string): ComponentType {
  const path = normalize(pathname);
  return ROUTES[path] ?? PREFIX_ROUTES.find(({ prefix }) => path.startsWith(prefix))?.page ?? NotFoundPage;
}

function AuthRoute({ pathname }: { pathname: string }) {
  const route = AUTH_ROUTES[normalize(pathname)];
  const page = route ? <route.page /> : <NotFoundPage />;
  return (
    <Suspense fallback={<LoadingState />}>
      {route?.guarded ? <RequireSession>{page}</RequireSession> : page}
    </Suspense>
  );
}

function Routes() {
  const pathname = usePathname();
  if (isAuthPath(pathname)) return <AuthRoute key={pathname} pathname={pathname} />;
  return (
    <RequireSession>
      <SignedInRoutes pathname={pathname} />
    </RequireSession>
  );
}

function SignedInRoutes({ pathname }: { pathname: string }) {
  const { state } = useSession();
  if (state.status === 'signed-in' && state.session.membership_kind === 'PREHIRE') return <PrehireRoutes pathname={pathname} />;
  const Page = routeFor(pathname);
  return (
    <MyPermissionsProvider>
      <PayGroupRolesProvider>
        <AppShell currentPath={pathname}>
          <Suspense fallback={<LoadingState />}>
            {/* key: a new page starts with fresh state */}
            <Page key={pathname.startsWith(DRAFTS_PREFIX) ? DRAFTS_PREFIX : pathname} />
          </Suspense>
        </AppShell>
      </PayGroupRolesProvider>
    </MyPermissionsProvider>
  );
}

/**
 * A pre-hire session (T-0264 S1) has one page: his own space. Every other address goes there (replaced, so Back
 * does not bounce), without the app's menu, top bar or permission lookups. UI only: the server answers 403
 * PREHIRE_ONLY on every other route.
 */
function PrehireRoutes({ pathname }: { pathname: string }) {
  const here = isSpacePath(pathname);
  useEffect(() => {
    if (!here) navigate(PREHIRE_PATHS.space, { replace: true });
  }, [here]);
  return (
    <Suspense fallback={<LoadingState />}>
      <PrehireShell>
        <Suspense fallback={<LoadingState />}>{here ? <PrehireSpacePage /> : <LoadingState />}</Suspense>
      </PrehireShell>
    </Suspense>
  );
}

/**
 * Public pages (no sign-in, no session request, no app shell): the letter check the QR code on an
 * HR letter opens (`/verify/<code>`, T-0123).
 */
function PublicRoute() {
  return (
    <Suspense fallback={<LoadingState />}>
      <VerifyLetterPage />
    </Suspense>
  );
}

/**
 * The invite link (`/invite/accept?token=…`, T-0093 part 3): no session request and no app shell — the person
 * is not a user of the company yet. The page starts a fresh sign-in; the callback page opens the session.
 */
function InviteRoute() {
  return (
    <Suspense fallback={<LoadingState />}>
      <AcceptInvitePage />
    </Suspense>
  );
}

export function App() {
  const pathname = usePathname();
  if (isPublicPath(pathname)) return <PublicRoute />;
  if (isInvitePath(pathname)) return <InviteRoute />;
  return (
    <SessionProvider>
      <Routes />
    </SessionProvider>
  );
}
