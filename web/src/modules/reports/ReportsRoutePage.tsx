import { type ComponentType, Suspense, lazy } from 'react';
import { usePathname } from '@/app/router';
import { LoadingState } from '@/components/states';
import { type ReportCode, reportCodeOf } from './paths';

// One lazy chunk per report: opening the catalog or one report never loads the other seven.
const PAGES: Record<ReportCode, ComponentType> = {
  HEADCOUNT: lazy(() => import('./HeadcountReportPage').then((module) => ({ default: module.HeadcountReportPage }))),
  ATTENDANCE: lazy(() => import('./AttendanceReportPage').then((module) => ({ default: module.AttendanceReportPage }))),
  LEAVE: lazy(() => import('./LeaveReportPage').then((module) => ({ default: module.LeaveReportPage }))),
  PAYROLL: lazy(() => import('./PayrollReportPage').then((module) => ({ default: module.PayrollReportPage }))),
  EXPIRING_DOCUMENTS: lazy(() =>
    import('./ExpiringDocumentsReportPage').then((module) => ({ default: module.ExpiringDocumentsReportPage })),
  ),
  EOS_LIABILITY: lazy(() => import('./EosLiabilityReportPage').then((module) => ({ default: module.EosLiabilityReportPage }))),
  LOANS: lazy(() => import('./LoansReportPage').then((module) => ({ default: module.LoansReportPage }))),
  DISCIPLINE: lazy(() => import('./DisciplineReportPage').then((module) => ({ default: module.DisciplineReportPage }))),
};

const CatalogPage = lazy(() => import('./ReportsCatalogPage').then((module) => ({ default: module.ReportsCatalogPage })));
const NotFoundPage = lazy(() => import('@/modules/home/NotFoundPage').then((module) => ({ default: module.NotFoundPage })));

/** `/reports` and `/reports/<report>` (the shell routes every `/reports…` path here). */
export function ReportsRoutePage() {
  const pathname = usePathname().replace(/\/+$/, '');
  const slug = pathname.startsWith('/reports/') ? pathname.slice('/reports/'.length) : '';
  const code = slug ? reportCodeOf(slug) : null;
  const Page = pathname === '/reports' ? CatalogPage : code ? PAGES[code] : NotFoundPage;
  return (
    <Suspense fallback={<LoadingState />}>
      <Page />
    </Suspense>
  );
}
