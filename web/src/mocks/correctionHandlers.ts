import { payrollResources } from '@datropix/i18n/payroll';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { unitOf } from '@/modules/payroll/correctionModel';
import { isKnownLineCode } from '@/modules/payroll/payrollModel';
import type {
  PayLine,
  PayrollRun,
  Payslip,
  PayslipCorrection,
  PayslipCorrectionDraft,
  PayslipCorrectionInput,
  PayslipCorrectionLine,
  PayslipCorrectionPreview,
} from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

/**
 * Corrections of locked payslips as `backend/crates/payroll/src/corrections.rs` (T-0203): the same answers, refusals and
 * rule of who settles the difference. Simplified: the half-wage limit is not played, the whole difference fits.
 */

export interface StoredCorrection {
  id: string;
  run_id: string;
  employee_id: string;
  seq: number;
  wrongLines: PayLine[];
  rightLines: PayLine[];
  byHand: string[];
  reason: string;
  consent_on: string | null;
  created_at: string;
  cancelled_at: string | null;
  cancel_reason: PayslipCorrection['cancel_reason'];
  /** The salary change dated in this closed month that made it. */
  salary_change?: NonNullable<PayslipCorrection['salary_change']>;
}

type Detail = { field: string; code: string };
const error = (status: number, code: string, details: Detail[] = []) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);

const total = (lines: readonly PayLine[], kind: PayLine['kind']) => lines.filter((line) => line.kind === kind).reduce((sum, { amount }) => sum + amount, 0);
const net = (lines: readonly PayLine[]) => total(lines, 'EARNING') - total(lines, 'DEDUCTION');
const differenceOf = (one: Pick<StoredCorrection, 'wrongLines' | 'rightLines'>) => net(one.rightLines) - net(one.wrongLines);
const stands = (one: StoredCorrection) => one.cancel_reason !== 'MISTAKE';

/** What the runs have of a correction: the lines that carry its id. */
function settlements(db: PayrollDb, one: StoredCorrection): PayslipCorrection['settlements'] {
  return db.runs
    .flatMap((run) => {
      const lines = (db.payslips.get(run.id) ?? []).flatMap((slip) => slip.lines).filter(({ correction }) => correction?.id === one.id);
      return lines.map(({ amount }) => ({ run_id: run.id, month: run.month, run_status: run.status, amount }));
    })
    .sort((a, b) => a.month.localeCompare(b.month));
}

/** The lines a run pays or takes for one person; what other runs have already is not owed again. */
export function correctionLines(db: PayrollDb, run: PayrollRun, employeeId: string): PayLine[] {
  return db.fixes.flatMap((one): PayLine[] => {
    const month = db.runs.find(({ id }) => id === one.run_id)!.month;
    if (one.employee_id !== employeeId || one.cancelled_at || month >= run.month) return [];
    const difference = differenceOf(one);
    const elsewhere = settlements(db, one).reduce((sum, part) => sum + (part.run_id === run.id ? 0 : part.amount), 0);
    const left = Math.abs(difference) - elsewhere;
    if (left <= 0) return [];
    const added = difference > 0;
    return [
      {
        code: added ? 'CORRECTION_ADDED' : 'CORRECTION_DEDUCTED',
        kind: added ? 'EARNING' : 'DEDUCTION',
        name_ar: `${added ? 'فرق تصحيح قسيمة' : 'استرداد فرق تصحيح قسيمة'} ${month}`,
        name_en: added ? `Correction of the ${month} payslip` : `Taken back: correction of the ${month} payslip`,
        amount: left,
        quantity: null,
        unit: null,
        rate_bp: null,
        correction: { id: one.id, month },
      },
    ];
  });
}

const handCode = (month: string) => `SALARY_DIFFERENCE_${month.replace('-', '_')}`;
/** The run that names its overtime paid by hand: the first open one of a later month. */
const handRun = (db: PayrollDb, one: StoredCorrection) => {
  const month = db.runs.find(({ id }) => id === one.run_id)!.month;
  return db.runs.find((run) => run.month > month && (db.payslips.get(run.id) ?? []).some((slip) => slip.employee_id === one.employee_id && slip.facts.outside_run?.some(({ code }) => code === handCode(month))));
};

/** Overtime paid by hand that a salary change moved: named beside the run that takes the correction, in no amount of it. */
export function correctionsByHand(db: PayrollDb, run: PayrollRun, employeeId: string): NonNullable<Payslip['facts']['outside_run']> {
  return db.fixes.flatMap((one) => {
    const month = db.runs.find(({ id }) => id === one.run_id)!.month;
    const hand = one.salary_change?.outside_run;
    const has = handRun(db, one);
    if (!hand || one.employee_id !== employeeId || one.cancelled_at || month >= run.month || (has && has.id !== run.id)) return [];
    return [{ code: handCode(month), name_ar: `فرق العمل الإضافي بعد تغيير الراتب ${month}`, name_en: `Overtime after the salary change, ${month}`, amount: hand.difference }];
  });
}

/** How many corrections a run has a part of (the preview of its deletion). */
export const correctionsIn = (db: PayrollDb, runId: string): number =>
  new Set((db.payslips.get(runId) ?? []).flatMap(({ lines }) => lines.flatMap(({ correction }) => (correction ? [correction.id] : [])))).size;

const OTHER_MODULES = /^(LOAN_INSTALLMENT|SALARY_ADVANCE|ADVANCE_RECOVERY|LOAN_PAYOUT|DISCIPLINARY_|SUSPENSION_UNPAID|CORRECTION_|ATTENDANCE_DIFFERENCE)/;
const neverAgain = (code: string, fromSheet: boolean) => OTHER_MODULES.test(code) || (code === 'LATE' && !fromSheet);
const DEDUCTIONS = /^(ABSENCE|UNPAID_LEAVE|WORK_DAYS_DEDUCTED|LATE|DAMAGE_OR_LOSS|TRAFFIC_FINE|PHONE_BILL|PRIOR_OVERPAYMENT|OTHER_DEDUCTION)$/;

export function createCorrectionHandlers(db: PayrollDb, calculate: (db: PayrollDb, run: PayrollRun) => void): RequestHandler[] {
  const employeeOf = (id: string) => db.people.employees.find((employee) => employee.id === id)!;
  const ref = (id: string) => {
    const { employee_code, full_name_ar, full_name_en } = employeeOf(id);
    return { id, employee_code, full_name_ar, full_name_en };
  };
  const ofPayslip = (runId: string, employeeId: string) => db.fixes.filter((one) => one.run_id === runId && one.employee_id === employeeId);
  const hasLeft = (id: string) => employeeOf(id).status !== 'ACTIVE';

  function nameOf({ code, name_ar, name_en }: PayLine) {
    const own = db.components.find((component) => component.code === code);
    const word = (locale: 'ar' | 'en') => (isKnownLineCode(code) ? (payrollResources[locale].line as Record<string, string>)[code] : undefined) ?? code;
    return { name_ar: name_ar ?? own?.name_ar ?? word('ar'), name_en: name_en ?? own?.name_en ?? word('en') };
  }

  function figures(wrong: PayLine[], right: PayLine[]): PayslipCorrection['figures'] {
    const keys = [...new Map([...wrong, ...right].map((line) => [`${line.kind}|${line.code}`, line])).values()];
    const side = (lines: PayLine[], of: PayLine) => {
      const found = lines.filter((line) => line.kind === of.kind && line.code === of.code);
      const unit = found.find((line) => line.unit)?.unit ?? null;
      const exact = unit ? found.reduce((sum, line) => sum + (line.quantity_x100 ?? (line.quantity ?? 0) * 100), 0) : null;
      return { amount: found.reduce((sum, { amount }) => sum + amount, 0), unit, quantity: exact === null ? null : Math.floor(exact / 100), half: unit === 'DAYS' && exact! % 100 !== 0 ? exact : null };
    };
    const lines = keys.map((line): PayslipCorrectionLine => {
      const [was, is] = [side(wrong, line), side(right, line)];
      return {
        code: line.code,
        kind: line.kind,
        ...nameOf(line),
        wrong_amount: was.amount,
        right_amount: is.amount,
        difference: line.kind === 'DEDUCTION' ? was.amount - is.amount : is.amount - was.amount,
        wrong_quantity: was.quantity,
        right_quantity: is.quantity,
        ...(was.half === null ? {} : { wrong_quantity_x100: was.half }),
        ...(is.half === null ? {} : { right_quantity_x100: is.half }),
        unit: was.unit ?? is.unit,
      };
    });
    return {
      lines,
      wrong_gross: total(wrong, 'EARNING'),
      right_gross: total(right, 'EARNING'),
      wrong_deductions: total(wrong, 'DEDUCTION'),
      right_deductions: total(right, 'DEDUCTION'),
      wrong_net: net(wrong),
      right_net: net(right),
      net_difference: net(right) - net(wrong),
      employer_difference: total(right, 'EMPLOYER') - total(wrong, 'EMPLOYER'),
    };
  }

  function view(one: StoredCorrection): PayslipCorrection {
    const parts = settlements(db, one);
    const locked = parts.reduce((sum, part) => sum + (part.run_status === 'LOCKED' ? part.amount : 0), 0);
    const owed = one.cancelled_at ? 0 : Math.max(0, Math.abs(differenceOf(one)) - locked);
    // Only hours paid by hand move: nothing is owed by a run, and it is open until a locked one named them.
    const named = one.salary_change?.outside_run ? (handRun(db, one)?.status ?? null) : 'LOCKED';
    const open = !one.cancelled_at && (owed > 0 || named !== 'LOCKED');
    const inRun = parts.some((part) => part.run_status !== 'LOCKED') || (named !== null && named !== 'LOCKED');
    return {
      id: one.id,
      run_id: one.run_id,
      month: db.runs.find(({ id }) => id === one.run_id)!.month,
      employee: ref(one.employee_id),
      seq: one.seq,
      status: one.cancel_reason === 'MISTAKE' ? 'CANCELLED' : !open ? 'SETTLED' : inRun ? 'IN_RUN' : 'WAITING',
      figures: figures(one.wrongLines, one.rightLines),
      still_owed: owed,
      waits_for: !open ? null : hasLeft(one.employee_id) ? 'FINAL_SETTLEMENT' : 'NEXT_RUN',
      settlements: parts,
      reason: one.reason,
      consent_on: one.consent_on,
      created_by: null,
      created_at: one.created_at,
      cancelled_at: one.cancelled_at,
      cancel_reason: one.cancel_reason,
      ...(one.salary_change ? { salary_change: one.salary_change } : {}),
    };
  }

  /** The payslip calculated once more with today's data; the stored run and payslips stay as they are. */
  function again(run: PayrollRun, employeeId: string): Payslip | null {
    const stored = db.payslips.get(run.id)!;
    const kept = { ...run };
    calculate(db, run);
    const now = db.payslips.get(run.id)!.find((slip) => slip.employee_id === employeeId) ?? null;
    db.payslips.set(run.id, stored);
    Object.assign(run, kept);
    return now;
  }

  interface Built {
    wrongLines: PayLine[];
    rightLines: PayLine[];
    byHand: string[];
    preview: PayslipCorrectionPreview;
  }

  function build(run: PayrollRun, slip: Payslip, draft: PayslipCorrectionDraft): Built | ReturnType<typeof error> {
    const before = ofPayslip(run.id, slip.employee_id);
    const standing = before.findLast(stands);
    const base = standing?.rightLines ?? slip.lines;
    const start = draft.start_from ?? 'DATA';
    const fromSheet = slip.facts.attendance?.sheets.some((sheet) => sheet.version_id !== null) ?? false;
    const typed = draft.lines ?? [];
    const problems = typed.flatMap(({ code }, index): Detail[] => {
      const field = `draft.lines[${index}].code`;
      if (fromSheet && ['ABSENCE', 'UNPAID_LEAVE', 'OVERTIME', 'LATE'].includes(code)) return [{ field, code: 'USE_SHEET' }];
      return unitOf(code, { start, fromSheet }) ? [] : [{ field, code: 'NOT_ALLOWED' }];
    });
    if (problems.length > 0) return error(400, 'VALIDATION_FAILED', problems);
    // As the server (`corrections::build`): all his overtime is paid by hand, so an hour typed here would be paid once more.
    const hand = slip.facts.outside_run?.find(({ code }) => code === 'OVERTIME');
    if (hand && !base.some(({ code }) => code === 'OVERTIME') && typed.some(({ code }) => code === 'OVERTIME')) return conflict('draft.lines', 'PAYMENT_WAY_NOT_ALLOWED');
    const now = start === 'DATA' ? again(run, slip.employee_id) : null;
    if (now?.facts.formula_stops) return conflict('draft.start_from', 'FORMULA_STOPPED');
    const handNow = now?.facts.outside_run?.find(({ code }) => code === 'OVERTIME');
    const calculated = now?.lines ?? null;
    if (start === 'DATA' && !calculated) return conflict('draft.start_from', hasLeft(slip.employee_id) ? 'NOT_IN_RUN' : 'NO_CONTRACT');

    const codes = new Set(typed.map(({ code }) => code));
    const held = new Set([...(standing?.byHand ?? []), ...(draft.keep ?? [])]);
    const keeps = ({ code }: PayLine) => neverAgain(code, fromSheet) || (held.has(code) && !codes.has(code));
    let right = calculated ? [...calculated.filter((line) => !keeps(line)), ...base.filter(keeps)] : [...base];
    const wage = total(
      base.filter(({ code }) => !['OVERTIME', 'WORK_DAYS_ADDED', 'CORRECTION_ADDED'].includes(code)),
      'EARNING',
    );
    for (const { code, days, minutes, amount } of typed) {
      const old = base.find((line) => line.code === code);
      const value = amount ?? (days != null ? Math.round((wage * days) / 30) : Math.round((wage * 3 * (minutes ?? 0)) / (2 * 240 * 60)));
      right = right.filter((line) => line.code !== code);
      if (value > 0) {
        right.push({
          code,
          kind: old?.kind ?? (DEDUCTIONS.test(code) ? 'DEDUCTION' : 'EARNING'),
          name_ar: old?.name_ar,
          name_en: old?.name_en,
          amount: value,
          quantity: days ?? minutes ?? null,
          unit: days != null ? 'DAYS' : minutes != null ? 'MINUTES' : null,
          rate_bp: null,
        });
      }
    }
    const shown = figures(base, right);
    const sheet = (fromSheet ? db.sheetDifferences?.get(slip.employee_id) : undefined) ?? { waiting: 0, added: 0 };
    const facts = right.map(({ code, amount, quantity }) => `${code}:${amount}:${quantity}`).sort();
    return {
      wrongLines: base,
      rightLines: right,
      byHand: [...held, ...codes],
      preview: {
        check: [before.length, net(base), ...facts].join('|'),
        changed: shown.lines.some((line) => line.wrong_amount !== line.right_amount || line.wrong_quantity !== line.right_quantity),
        consent_required: shown.net_difference < 0,
        waits_for: shown.net_difference === 0 ? null : hasLeft(slip.employee_id) ? 'FINAL_SETTLEMENT' : 'NEXT_RUN',
        attendance: { from_sheet: fromSheet, differences_waiting: sheet.waiting, differences_added: sheet.added },
        late_minutes_changed: false,
        ...(hand ? { overtime_by_hand: hand } : {}),
        overtime_by_hand_changed: now !== null && JSON.stringify([handNow?.minutes, handNow?.amount]) !== JSON.stringify([hand?.minutes, hand?.amount]),
        figures: shown,
      },
    };
  }

  function locked(params: Record<string, unknown>): { run: PayrollRun; slip: Payslip } | ReturnType<typeof error> {
    const run = db.runs.find(({ id }) => id === params.runId);
    const slip = run && db.payslips.get(run.id)?.find(({ employee_id }) => employee_id === params.employeeId);
    if (!run || !slip) return error(404, 'NOT_FOUND');
    if (run.status !== 'LOCKED') return conflict('status', 'NOT_LOCKED');
    if (db.myEmployeeId === slip.employee_id) return error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]);
    return { run, slip };
  }

  /** Runs of later months that are calculated, not sent, and have him: they ask for a new calculation. */
  function markLater(run: PayrollRun, employeeId: string) {
    for (const later of db.runs) {
      const covers = db.payslips.get(later.id)?.some((slip) => slip.employee_id === employeeId);
      if (later.month > run.month && later.status === 'CALCULATED' && covers) later.needs_recalculation = true;
    }
  }

  return [
    http.get('*/v1/payroll/payslip-corrections', () => {
      const items = db.fixes.map(view).filter(({ status }) => status === 'WAITING' || status === 'IN_RUN');
      return HttpResponse.json({ items: items.sort((a, b) => a.month.localeCompare(b.month)) });
    }),
    http.get('*/v1/payroll/runs/:runId/payslips/:employeeId/corrections', ({ params }) => {
      const [runId, employeeId] = [String(params.runId), String(params.employeeId)];
      if (!db.payslips.get(runId)?.some((slip) => slip.employee_id === employeeId)) return error(404, 'NOT_FOUND');
      return HttpResponse.json({ items: ofPayslip(runId, employeeId).map(view) });
    }),
    http.post('*/v1/payroll/runs/:runId/payslips/:employeeId/corrections/preview', async ({ params, request }) => {
      const found = locked(params);
      if (!('slip' in found)) return found;
      const built = build(found.run, found.slip, (await request.json()) as PayslipCorrectionDraft);
      return 'preview' in built ? HttpResponse.json(built.preview) : built;
    }),
    http.post('*/v1/payroll/runs/:runId/payslips/:employeeId/corrections', async ({ params, request }) => {
      const input = (await request.json()) as PayslipCorrectionInput;
      const length = [...input.reason.trim()].length;
      if (length < 10 || length > 500) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'OUT_OF_RANGE' }]);
      const found = locked(params);
      if (!('slip' in found)) return found;
      const { run, slip } = found;
      const built = build(run, slip, input.draft);
      if (!('preview' in built)) return built;
      const { preview, wrongLines, rightLines, byHand } = built;
      if (preview.check !== input.check) return conflict('check', 'CHANGED');
      if (!preview.changed) return conflict('draft', 'NO_DIFFERENCE');
      const consent = preview.consent_required ? (input.consent_on ? null : 'REQUIRED') : input.consent_on ? 'NOT_ALLOWED' : null;
      if (consent) return error(400, 'VALIDATION_FAILED', [{ field: 'consent_on', code: consent }]);
      const one: StoredCorrection = {
        id: `96000000-0000-4000-8000-${String(++db.seq).padStart(12, '0')}`,
        run_id: run.id,
        employee_id: slip.employee_id,
        seq: ofPayslip(run.id, slip.employee_id).length + 1,
        wrongLines,
        rightLines,
        byHand,
        reason: input.reason.trim(),
        consent_on: input.consent_on ?? null,
        created_at: new Date().toISOString(),
        cancelled_at: null,
        cancel_reason: null,
      };
      db.fixes.push(one);
      if (differenceOf(one) !== 0) markLater(run, slip.employee_id);
      return HttpResponse.json(view(one), { status: 201 });
    }),
    http.post('*/v1/payroll/payslip-corrections/:id/cancel', async ({ params, request }) => {
      const { reason } = (await request.json()) as { reason: 'MISTAKE' | 'FINAL_SETTLEMENT' };
      const one = db.fixes.find(({ id }) => id === params.id);
      if (!one) return error(404, 'NOT_FOUND');
      if (one.cancelled_at) return conflict('status', 'CANCELLED');
      const mistake = reason === 'MISTAKE';
      const later = ofPayslip(one.run_id, one.employee_id).some((other) => other.seq > one.seq && stands(other));
      if (mistake && later) return conflict('seq', 'LATER_CORRECTION');
      const parts = settlements(db, one);
      const inTheWay = parts.some(({ run_status: status }) => status === 'REVIEWED' || status === 'APPROVED' || (mistake && status === 'LOCKED'));
      if (inTheWay) return conflict('status', 'IN_SENT_RUN');
      if (!mistake && !hasLeft(one.employee_id)) return conflict('reason', 'NOT_LEFT');
      if (!mistake && view(one).waits_for === null) return conflict('reason', 'NOTHING_OWED');
      for (const run of db.runs) {
        if (run.status === 'CALCULATED' && parts.some(({ run_id }) => run_id === run.id)) run.needs_recalculation = true;
      }
      one.cancelled_at = new Date().toISOString();
      one.cancel_reason = reason;
      return HttpResponse.json(view(one));
    }),
    http.get('*/v1/payroll/payslip-corrections/:id/pdf', ({ params }) =>
      db.fixes.some(({ id }) => id === params.id)
        ? new HttpResponse(new Blob(['%PDF-mock'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } })
        : error(404, 'NOT_FOUND'),
    ),
  ];
}
