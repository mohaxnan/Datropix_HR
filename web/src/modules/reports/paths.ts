import type { Schemas } from '@datropix/api-client';

export type ReportCode = Schemas['ReportCode'];

/** The catalog groups (decision R2): one line per report under its group, in this order. */
export const REPORT_GROUPS: ReadonlyArray<{ key: 'people' | 'time' | 'money' | 'risk'; codes: readonly ReportCode[] }> = [
  { key: 'people', codes: ['HEADCOUNT'] },
  { key: 'time', codes: ['ATTENDANCE', 'LEAVE'] },
  { key: 'money', codes: ['PAYROLL', 'EOS_LIABILITY', 'LOANS'] },
  { key: 'risk', codes: ['EXPIRING_DOCUMENTS', 'DISCIPLINE'] },
];

/** `EXPIRING_DOCUMENTS` → `expiring-documents` (the page path and the export file name). */
export function reportSlug(code: ReportCode): string {
  return code.toLowerCase().replace(/_/g, '-');
}

export function reportCodeOf(slug: string): ReportCode | null {
  return REPORT_GROUPS.flatMap((group) => group.codes).find((code) => reportSlug(code) === slug) ?? null;
}

export const REPORT_PATHS = {
  catalog: '/reports',
  report: (code: ReportCode) => `/reports/${reportSlug(code)}`,
};
