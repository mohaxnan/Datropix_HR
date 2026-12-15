import type { HandoverInput, PayrollReport } from '@/modules/reports/reportsApi';

/** Who is on the salary handover sheet (spec 14 §3.2). */
export type HandoverChoice = 'all' | 'dept' | 'some';
export type HandoverRow = PayrollReport['items'][number];

/** The server takes 1–500 chosen employees in one request. */
export const HANDOVER_MAX_CHOSEN = 500;

export interface HandoverTotals {
  count: number;
  gross: number;
  deductions: number;
  net: number;
  /** What is really handed over: only amounts above zero. */
  due: number;
  /** People with nothing to hand over: on the list, without a page of their own. */
  withoutAmount: number;
}

export function handoverTotals(rows: readonly HandoverRow[]): HandoverTotals {
  const out: HandoverTotals = { count: rows.length, gross: 0, deductions: 0, net: 0, due: 0, withoutAmount: 0 };
  for (const row of rows) {
    out.gross += row.gross;
    out.deductions += row.deductions;
    out.net += row.net;
    if (row.net > 0) out.due += row.net;
    else out.withoutAmount += 1;
  }
  return out;
}

/** Rows whose name (either language) or employee number contains the text. */
export function searchRows(rows: readonly HandoverRow[], query: string): HandoverRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...rows];
  return rows.filter(({ employee }) =>
    [employee.full_name_ar, employee.full_name_en, employee.employee_code].some((text) => text.toLowerCase().includes(needle)),
  );
}

/** The request for the sheet. `layout` and `language` are for the PDF only: the workbook ignores them. */
export function handoverBody({
  runId,
  choice,
  unit,
  chosen,
  pdf,
}: {
  runId: string;
  choice: HandoverChoice;
  unit: string | undefined;
  chosen: readonly string[];
  pdf: { language: 'AR' | 'EN'; perEmployee: boolean } | null;
}): HandoverInput {
  return {
    run_id: runId,
    ...(choice === 'dept' && unit ? { org_unit_id: unit } : {}),
    ...(choice === 'some' ? { employee_ids: [...chosen] } : {}),
    ...(pdf ? { language: pdf.language, layout: pdf.perEmployee ? 'PER_EMPLOYEE' : 'LIST' } : {}),
  };
}

const REFUSALS: Record<string, string> = {
  TOO_MANY_ROWS: 'hs.tooMany',
  NOT_IN_RUN: 'hs.notInRun',
  NO_EMPLOYEES: 'hs.empty',
  NOTHING_TO_HAND_OVER: 'hs.noAmountToPrint',
  OUT_OF_RANGE: 'hs.maxChosen',
};

/** A refused file → the sentence to show (i18n key), or null for a general failure. */
export function handoverRefusal(details: ReadonlyArray<{ field: string; code: string }>): string | null {
  return details.map((detail) => REFUSALS[detail.code]).find((key) => key !== undefined) ?? null;
}
