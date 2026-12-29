import type { LoadState } from '@/lib/apiResult';
import { isOpenRun } from '../entryMonth';
import { carriedOf, carriedTotal, notPricedInRun, notPricedOf, notPricedText, warningKey } from '../payrollModel';
import type { PayrollRun, Payslip } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { LineButton } from './RunLine';

/** Said by the server on every payslip, but about the month of the whole run. */
const ABOUT_THE_MONTH = ['NO_ATTENDANCE_RECORDED', 'ATTENDANCE_PARTIAL', 'ATTENDANCE_SOURCE_CHANGED'] as const;
type AboutTheMonth = (typeof ABOUT_THE_MONTH)[number];
/** The chip of the attendance sheet says this one. */
const SAID_BY_CHIP = 'ATTENDANCE_NOT_CONFIRMED';

/** The warnings about this one person. */
export const ownWarnings = ({ warnings }: Pick<Payslip, 'warnings'>): string[] =>
  warnings.filter((code) => code !== SAID_BY_CHIP && !ABOUT_THE_MONTH.some((one) => one === code));

/** Minutes or missing punches that were counted and not deducted. Overtime that is not paid may be owed to him. */
function onlyNotDeducted(payslip: Pick<Payslip, 'facts'>): boolean {
  const { early, short, missing, overtime } = notPricedOf(payslip);
  return overtime === 0 && early + short + missing > 0;
}

/**
 * The warnings that put a sign beside the name: all but attendance that was only not deducted. The run notes, the
 * dialog before sending and the person's panel say that one. A code this version does not know keeps its sign.
 */
export const signWarnings = (payslip: Pick<Payslip, 'warnings' | 'facts'>): string[] =>
  ownWarnings(payslip).filter((code) => code !== 'ATTENDANCE_NOT_PRICED' || !onlyNotDeducted(payslip));

/** What the calculation says about the run as a whole; each is said once, never per person. */
export interface PayNotesOfRun {
  /** Where attendance came from, or that there was none: behind the attendance chip and before sending. */
  attendance: AboutTheMonth[];
  /** Attendance that changed no pay. */
  notPriced: ReturnType<typeof notPricedInRun>;
  /** Amounts a legal cap moved to the next month. */
  carried: { people: number; amount: number } | null;
  /** People with a warning of their own; null = the payslips are not read. */
  warned: number | null;
}

const NOTHING: PayNotesOfRun = { attendance: [], notPriced: null, carried: null, warned: null };

export function payNotesOf(state: LoadState<{ payslips: readonly Payslip[] }>): PayNotesOfRun {
  if (state.status !== 'ready') return NOTHING;
  const { payslips } = state.data;
  const carried = payslips.map(carriedOf).filter((lines) => lines.length > 0);
  return {
    attendance: ABOUT_THE_MONTH.filter((code) => payslips.some(({ warnings }) => warnings.includes(code))),
    notPriced: notPricedInRun(payslips),
    carried: carried.length > 0 ? { people: carried.length, amount: carried.reduce((total, lines) => total + carriedTotal(lines), 0) } : null,
    warned: payslips.filter((payslip) => ownWarnings(payslip).length > 0).length,
  };
}

/** The same notes as paragraphs, wherever they are shown. */
export function PayNotes({ run, notes, attendance = true, onWarned }: { run: Pick<PayrollRun, 'status'>; notes: PayNotesOfRun; attendance?: boolean; /** Leads to the people with warnings; without it there is no way from here. */ onWarned?: () => void }) {
  const { t } = usePayrollTranslation();
  const { notPriced, carried } = notes;
  return (
    <>
      {attendance ? notes.attendance.map((code) => <p key={code}>{t(warningKey(code, isOpenRun(run)))}</p>) : null}
      {/* Once sent, "review it before sending" is no longer true (T-0231 s2). */}
      {notPriced ? (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <p className="min-w-0 flex-1 basis-56">{t(isOpenRun(run) ? 'run.notPriced' : 'run.notPricedSent', { employees: notPriced.employees, items: notPricedText(t, notPriced) })}</p>
          {onWarned ? <LineButton onClick={onWarned}>{t('runPage.line.people')}</LineButton> : null}
        </div>
      ) : null}
      {carried ? (
        <p>
          {t('carried.runSummary', { count: carried.people })} <Sar halalas={carried.amount} unit />
        </p>
      ) : null}
    </>
  );
}
