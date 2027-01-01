import type { Schemas } from '@datropix/api-client';
import type { Loan } from '@/modules/loans/loanTypes';
import { fileCounts } from './filesHandlers';
import type { LoansDb } from './loansHandlers';
import { Refusal, sumOf } from './loansRules';

/**
 * The employee's consent to a loan deduction, after `crates/loans/src/{consent,consent_answer}.rs` (T-0228):
 * the state of a loan, the question with its figures, his answer, and HR asking him.
 */

type Check = Schemas['LoanConsentCheck'];
type State = Schemas['LoanConsentState'];
type Figures = Schemas['LoanConsentFigures'];
type Question = Schemas['LoanConsentQuestion'];
/** Open installments of one loan, whatever their state: month and amount. */
type Due = ReadonlyArray<{ due_month: string; amount: number }>;

export const SHARE_LIMIT_BP = 1000;
export const WAGE = 1_000_000;
/** Answers one loan may ever have. */
const MAX_ANSWERS = 100;

const conflict = (field: string, code: string) => new Refusal(409, [{ field, code }]);
const dueOf = (loan: Loan): Due => loan.installments.filter((item) => item.status === 'SCHEDULED');
const inMonth = (due: Due, month: string) => sumOf(due.filter((item) => item.due_month === month));
const largest = (due: Due) => Math.max(0, ...due.map((item) => inMonth(due, item.due_month)));
export const shareOf = (amount: number) => Math.ceil((amount * 10_000) / WAGE);
/** The band of a share (T-0233b, `approvals::money::ShareBand`). */
export const bandOf = (share: number): Schemas['ShareBand'] =>
  share <= SHARE_LIMIT_BP ? 'WITHIN_LIMIT' : share <= 2000 ? 'ABOVE_LIMIT' : share <= 3334 ? 'UP_TO_A_THIRD' : 'ABOVE_A_THIRD';

/** The month of `due` in which it takes the most together with `others`; the earliest one when equal. */
export function heaviest(due: Due, others: readonly Loan[]) {
  const months = [...new Set(due.map((item) => item.due_month))].sort();
  return months
    .map((month) => ({ month, together: inMonth(due, month) + others.reduce((sum, one) => sum + inMonth(dueOf(one), month), 0) }))
    .reduce((most, one) => (one.together > most.together ? one : most), { month: '', together: 0 });
}

const runningBeside = (db: LoansDb, loan: Loan) => db.loans.filter((one) => one !== loan && one.employee_id === loan.employee_id && one.status === 'ACTIVE');
/** The mock adds loans in the order they were requested. */
const isBefore = (db: LoansDb, one: Loan, other: Loan) => db.loans.indexOf(one) < db.loans.indexOf(other);

/** The consent of `loan` itself for what it takes now; `null` = none. */
function ownConsent(db: LoansDb, loan: Loan, due: Due): State | null {
  const own = largest(due);
  const others = runningBeside(db, loan);
  const last = db.answers.get(loan.id)?.[0];
  if (last?.answer === 'AGREED') {
    const earlier = heaviest(due, others.filter((one) => isBefore(db, one, loan))).together;
    if (own <= last.figures.installment && earlier <= (last.figures.together ?? 0)) return 'GIVEN';
  }
  if (last?.answer === 'REFUSED' && own >= last.figures.installment && heaviest(due, others).together >= (last.figures.together ?? 0)) return 'REFUSED';
  if (own <= (db.consents.get(loan.id) ?? -1)) return 'GIVEN';
  return fileCounts(db.files, 'loan_paper', loan.id).file_count > 0 ? 'SIGNED_PAPER' : null;
}

/** What the loans take together in the heaviest month of this one, and whether his consent is there. */
export function consentCheck(db: LoansDb, loan: Loan, due: Due = dueOf(loan)): Check | undefined {
  if ((loan.status !== 'PENDING' && loan.status !== 'ACTIVE') || due.length === 0) return undefined;
  const others = runningBeside(db, loan);
  const { month, together } = heaviest(due, others);
  const share = shareOf(together);
  // The consent to a later loan was asked for with this one counted in; his no to it says nothing about this one.
  const later = others.filter((one) => isBefore(db, loan, one)).map((one) => ownConsent(db, one, dueOf(one)));
  const state = share <= SHARE_LIMIT_BP ? 'NOT_NEEDED' : (ownConsent(db, loan, due) ?? later.find((one) => one !== null && one !== 'REFUSED') ?? 'MISSING');
  return { state, month, together, share_bp: share, share_band: bandOf(share), limit_bp: SHARE_LIMIT_BP, ticked_for_him: false };
}

/** No approval and no payout in this state. */
export const stops = (check: Check | undefined) => check?.state === 'MISSING' || check?.state === 'REFUSED';

/** What the last approval and the payout answer without his consent; `null` = nothing stands in the way. */
export function consentProblem(db: LoansDb, loan: Loan): { field: string; code: string } | null {
  const check = consentCheck(db, loan);
  return stops(check) ? { field: 'consent', code: check!.state === 'REFUSED' ? 'CONSENT_REFUSED' : 'CONSENT_REQUIRED' } : null;
}

function figuresOf(db: LoansDb, loan: Loan): Figures | null {
  const check = consentCheck(db, loan);
  if (!check) return null;
  const loans = db.loans
    .filter((one) => one === loan || runningBeside(db, loan).includes(one))
    .map((one) => ({ loan_id: one.id, kind: one.kind, loan_type: one.loan_type, amount: inMonth(dueOf(one), check.month) }))
    .filter((part) => part.amount > 0);
  return {
    principal: loan.principal,
    installment: largest(dueOf(loan)),
    month: check.month,
    together: check.together,
    monthly_wage: WAGE,
    share_bp: check.share_bp!,
    share_band: bandOf(check.share_bp!),
    limit_bp: check.limit_bp,
    other_loans: Math.max(0, loans.length - 1),
    loans,
  };
}

export function consentQuestion(db: LoansDb, loan: Loan): Question {
  const check = consentCheck(db, loan) ?? null;
  return {
    loan_id: loan.id,
    check,
    can_answer: check?.state === 'MISSING' && loan.employee_id === db.meEmployeeId,
    figures: figuresOf(db, loan),
    answers: db.answers.get(loan.id) ?? [],
  };
}

/** Writes his answer to the figures as they are now. */
export function putAnswer(db: LoansDb, loan: Loan, answer: Schemas['LoanConsentAnswerKind'], answered_at = new Date().toISOString()) {
  db.answers.set(loan.id, [{ answer, answered_at, figures: figuresOf(db, loan)! }, ...(db.answers.get(loan.id) ?? [])]);
}

/** His own answer, with the figures he saw. */
export function answerConsent(db: LoansDb, loan: Loan, input: Schemas['LoanConsentInput']): Question {
  if (loan.employee_id !== db.meEmployeeId) throw new Refusal(403, []);
  const asked = consentQuestion(db, loan);
  if (!asked.can_answer) {
    const last = asked.answers[0]?.answer;
    const stands = last !== undefined && asked.check?.state === (last === 'AGREED' ? 'GIVEN' : 'REFUSED');
    if (!stands) throw conflict('answer', 'NOT_ASKED');
    if (last === input.answer) return asked;
    throw conflict('answer', 'ALREADY_ANSWERED');
  }
  const now = asked.figures!;
  if (input.installment !== now.installment || input.together !== now.together || input.share_bp !== now.share_bp) throw conflict('together', 'STALE');
  if (asked.answers.length >= MAX_ANSWERS) throw conflict('answer', 'TOO_MANY');
  putAnswer(db, loan, input.answer);
  return consentQuestion(db, loan);
}

/** HR asks him: one notice a day for a loan, nothing else changes. */
export function askConsent(db: LoansDb, loan: Loan): Question {
  if (loan.employee_id === db.meEmployeeId) throw new Refusal(400, [{ field: 'loan_id', code: 'OWN_LOAN' }]);
  const question = consentQuestion(db, loan);
  if (question.check?.state !== 'MISSING') throw conflict('answer', 'NOT_ASKED');
  if (db.withoutAccount.has(loan.employee_id)) throw conflict('employee_id', 'NO_ACCOUNT');
  db.asked.add(`${loan.id} ${db.today}`);
  return question;
}
