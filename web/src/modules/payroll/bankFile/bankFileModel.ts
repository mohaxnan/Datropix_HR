import type { Schemas } from '@datropix/api-client';
import { isCivilDate } from '@datropix/date-utils';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { PAYROLL_PATHS } from '../paths';
import type { WpsHeaderGap, WpsSkipReason } from '../payrollTypes';

// The bank file (WPS) of a locked run and the Mudad pre-check (T-0244 S9a, knowledge/payroll-exports-and-part-time.md
// §8 and §12.2). The file goes to the bank; the bank pays, stamps it and gives it back, and only that returned file is
// uploaded to Mudad. Nothing here is a "Mudad file".

export type WageType = Schemas['WageType'];
export type FileLanguage = Schemas['FileLanguage'];
export type MudadCheck = Schemas['MudadCheck'];
export type MudadFinding = Schemas['MudadFinding'];
export type MudadLevel = Schemas['MudadLevel'];
export type MudadFindingCode = Schemas['MudadFindingCode'];

export const WAGE_TYPES: readonly WageType[] = ['WAGES', 'SETTLEMENTS'];
export const FILE_LANGUAGES: readonly FileLanguage[] = ['AR', 'EN'];

/** The header gaps in the order the file carries them. */
export const HEADER_GAPS: readonly WpsHeaderGap[] = ['PAYROLL_BANK', 'BANK_ESTABLISHMENT_ID', 'ESTABLISHMENT_ACCOUNT', 'MHRSD_ESTABLISHMENT_NUMBER'];

/** The legal entities tab of the company page: where the establishment's own numbers are kept. */
export const LEGAL_ENTITIES_PATH = '/admin/company?tab=entities';
/** The payroll settings, at the cash exemption (Art. 90). */
export const CASH_EXEMPTION_PATH = '/admin/settings/payroll?focus=payroll.cash_exemption_reference';

/**
 * Where a missing header field is recorded: every one of them, the payroll IBAN included (#818), is on the legal
 * entity. Null stays possible for a gap a later server adds before a screen records it.
 */
export function headerGapFix(gap: WpsHeaderGap): string | null {
  return HEADER_GAPS.includes(gap) ? LEGAL_ENTITIES_PATH : null;
}

/** The header gaps of a file in file order; unknown values of a newer server last, as sent. */
export function orderedGaps(gaps: readonly WpsHeaderGap[] | undefined): WpsHeaderGap[] {
  const given = new Set(gaps ?? []);
  return [...HEADER_GAPS.filter((gap) => given.has(gap)), ...[...given].filter((gap) => !HEADER_GAPS.includes(gap))];
}

/**
 * Where a person left out of the bank file is put right, or null when there is nothing to put right (paid already,
 * or paid with a later salary).
 */
export function skipFix(reason: WpsSkipReason, employeeId: string, runId: string | null): string | null {
  switch (reason) {
    case 'NO_IBAN':
      return PEOPLE_PATHS.editEmployee(employeeId, 'iban');
    case 'NO_ID_NUMBER':
      return PEOPLE_PATHS.editEmployee(employeeId, 'id_number');
    case 'CASH':
    case 'MISSING_ACCOUNT':
      return PEOPLE_PATHS.employeePay(employeeId);
    case 'NET_NOT_POSITIVE':
    case 'SPLIT_MISMATCH':
      return runId ? PAYROLL_PATHS.payslip(runId, employeeId) : null;
    default:
      return null;
  }
}

/** i18n key of the value date problem, or null. The server answers the same with 400 `value_date` IN_THE_PAST. */
export function valueDateProblem(value: string, today: string): string | null {
  const day = value.trim();
  if (!day) return 'bankFile.error.valueDateRequired';
  if (!isCivilDate(day)) return 'bankFile.error.valueDateFormat';
  if (day < today) return 'bankFile.error.IN_THE_PAST';
  return null;
}

/** Server `details` → the dialog's field → i18n key. */
export function bankFileServerErrors(details: ReadonlyArray<{ field: string; code: string }>): { value_date?: string } {
  const valueDate = details.find((detail) => detail.field === 'value_date');
  if (!valueDate) return {};
  return { value_date: valueDate.code === 'IN_THE_PAST' ? 'bankFile.error.IN_THE_PAST' : 'bankFile.error.valueDateFormat' };
}

// --- the Mudad pre-check ---------------------------------------------------------------------------

/** How Mudad treats a finding, the hardest first. */
export const MUDAD_LEVELS: readonly MudadLevel[] = ['ERROR', 'VIOLATION', 'ALERT', 'UNCHECKED'];

/** The findings under their level, in the server's order inside each level; empty levels are left out. */
export function findingsByLevel(findings: readonly MudadFinding[]): Array<{ level: MudadLevel; findings: MudadFinding[] }> {
  return MUDAD_LEVELS.map((level) => ({ level, findings: findings.filter((finding) => finding.level === level) })).filter(
    (group) => group.findings.length > 0,
  );
}

/** People with at least one finding of this level (a person may have several). */
export function peopleAt(findings: readonly MudadFinding[]): number {
  return new Set(findings.map((finding) => finding.employee_id)).size;
}

/** Where a finding is put right: the link and the i18n key of its words. Null = nothing on our side to change. */
export function findingFix(finding: MudadFinding, runId: string): { href: string; label: string } | null {
  const id = finding.employee_id;
  switch (finding.code) {
    case 'NOT_SPLIT':
    case 'DEDUCTIONS_OVER_HALF':
    case 'PAID_TWICE':
      return { href: PAYROLL_PATHS.payslip(runId, id), label: 'mudad.fix.payslip' };
    case 'BASIC_ABOVE_GOSI_WAGE':
    case 'BASIC_BELOW_HALF_GOSI_WAGE':
    case 'GOSI_WAGE_UNKNOWN':
      return { href: PEOPLE_PATHS.employeePay(id), label: 'mudad.fix.gosiWage' };
    case 'CASH_NOT_EXEMPT':
      return { href: CASH_EXEMPTION_PATH, label: 'mudad.fix.cashExemption' };
    case 'OVER_30_DAYS_SINCE_LAST_WAGE':
      return { href: PAYROLL_PATHS.openSalaries, label: 'mudad.fix.openSalaries' };
    case 'NOT_IN_FILE': {
      const href = finding.skip_reason ? skipFix(finding.skip_reason, id, runId) : null;
      return href ? { href, label: `mudad.fix.skip.${finding.skip_reason}` } : null;
    }
    default:
      return null;
  }
}
