import { describe, expect, it } from 'vitest';
import {
  type CaseFields,
  caseStage,
  decisionDueOn,
  employeeActions,
  moneyState,
  needsEmployee,
  refundOf,
  stageDeadline,
  stepOf,
  tellBy,
  textError,
  validateAnswer,
} from './caseModel';

const TODAY = '2026-12-12';

function base(overrides: Partial<CaseFields> = {}): CaseFields {
  return {
    status: 'PENDING_APPROVAL',
    penalty: { kind: 'DEDUCTION', deduction_bp: 2_500, suspension_days: null },
    created_at: '2026-12-10T07:00:00Z',
    statement_due_on: '2026-12-15',
    statement_submitted_at: null,
    acknowledged_at: null,
    objection_deadline: null,
    objection_status: null,
    deduction_status: 'PENDING',
    deduction_amount: 6_250,
    deducted_amount: 0,
    effective_amount: 6_250,
    deduct_month: '2026-12',
    ...overrides,
  };
}

const approved = (overrides: Partial<CaseFields> = {}) =>
  base({ status: 'APPROVED', objection_deadline: '2027-01-10', deduction_status: 'SCHEDULED', ...overrides });

describe('caseStage (spec 09 §0.1, D1)', () => {
  it('S1 while the statement window is open and no statement came (last day included)', () => {
    expect(caseStage(base(), TODAY)).toBe('S1');
    expect(caseStage(base({ statement_due_on: TODAY }), TODAY)).toBe('S1');
  });
  it('S0 while HR has still to tell him, whatever his window says; the steps and the deadline follow (T-0327)', () => {
    const untold = base({ tell_by_task: true, told_at: null, statement_due_on: null });
    expect(caseStage(untold, TODAY)).toBe('S0');
    expect(stepOf('S0')).toEqual({ current: 1, ended: false });
    expect(stageDeadline('S0', untold)).toBeNull();
    expect(tellBy({ discovered_on: '2026-12-01' })).toBe('2026-12-31');
    expect(caseStage(base({ tell_by_task: true, told_at: '2026-12-11T08:00:00Z' }), TODAY)).toBe('S1');
    // Ended before: it stays what it ended as.
    expect(caseStage(base({ tell_by_task: true, told_at: null, status: 'CANCELLED' }), TODAY)).toBe('S8');
  });
  it('S2 once the statement is in, the window is over, or the case has no window (before T-0142)', () => {
    expect(caseStage(base({ statement_submitted_at: '2026-12-11T06:40:00Z' }), TODAY)).toBe('S2');
    expect(caseStage(base({ statement_due_on: '2026-12-11' }), TODAY)).toBe('S2');
    expect(caseStage(base({ statement_due_on: null }), TODAY)).toBe('S2');
  });
  it('S3 decided with the objection period open; S5 after it with no objection', () => {
    expect(caseStage(approved(), TODAY)).toBe('S3');
    expect(caseStage(approved({ objection_deadline: TODAY }), TODAY)).toBe('S3');
    expect(caseStage(approved({ objection_deadline: '2026-12-11' }), TODAY)).toBe('S5');
  });
  it('S4 open objection; S5 rejected / amended / withdrawn; S6 accepted', () => {
    expect(caseStage(approved({ objection_status: 'SUBMITTED' }), TODAY)).toBe('S4');
    for (const status of ['REJECTED', 'AMENDED', 'WITHDRAWN'] as const) expect(caseStage(approved({ objection_status: status }), TODAY)).toBe('S5');
    expect(caseStage(approved({ objection_status: 'ACCEPTED' }), TODAY)).toBe('S6');
  });
  it('S7 not approved, S8 cancelled', () => {
    expect(caseStage(base({ status: 'REJECTED' }), TODAY)).toBe('S7');
    expect(caseStage(base({ status: 'CANCELLED' }), TODAY)).toBe('S8');
  });
  it('maps every stage to a stepper position', () => {
    expect(stepOf('S1')).toEqual({ current: 1, ended: false });
    expect(stepOf('S4')).toEqual({ current: 3, ended: false });
    expect(stepOf('S6')).toEqual({ current: 4, ended: false });
    expect(stepOf('S7')).toEqual({ current: 2, ended: true });
  });
});

describe('legal clocks', () => {
  it('decision limit = later of statement date / window end + 30 days (A1)', () => {
    expect(decisionDueOn(base())).toBe('2027-01-14');
    expect(decisionDueOn(base({ statement_submitted_at: '2026-12-11T06:40:00Z' }))).toBe('2027-01-14');
    expect(decisionDueOn(base({ statement_due_on: '2026-12-11', statement_submitted_at: '2026-12-11T22:30:00Z' }))).toBe('2027-01-11');
    expect(decisionDueOn(base({ statement_due_on: null }))).toBeNull();
  });
  it('the countdown follows the stage', () => {
    expect(stageDeadline('S1', base())).toBe('2026-12-15');
    expect(stageDeadline('S3', approved())).toBe('2027-01-10');
    expect(stageDeadline('S4', approved(), '2026-12-30')).toBe('2026-12-30');
    expect(stageDeadline('S5', approved())).toBeNull();
  });
});

describe('money status', () => {
  it('no money for a warning; payroll status otherwise', () => {
    expect(moneyState(base({ penalty: { kind: 'WRITTEN_WARNING', deduction_bp: null, suspension_days: null }, deduction_amount: 0 })).key).toBe('none');
    expect(moneyState(base()).key).toBe('pending');
    expect(moneyState(approved())).toEqual({ key: 'scheduled', month: '2026-12' });
    expect(moneyState(approved({ deduction_status: 'ON_HOLD', objection_status: 'SUBMITTED' })).key).toBe('on_hold');
    expect(moneyState(base({ status: 'REJECTED', deduction_status: 'CANCELLED' })).key).toBe('cancelled');
  });
  it('a refund when an answer lowered money already deducted (62.50 → 25.00 = 37.50)', () => {
    const amended = approved({ objection_status: 'AMENDED', deduction_status: 'DEDUCTED', deducted_amount: 6_250, effective_amount: 2_500 });
    expect(refundOf(amended)).toBe(3_750);
    expect(moneyState(amended)).toEqual({ key: 'refund', amount: 3_750 });
    // HR passes the objection's refund_due (exact after a payroll refunded part of it).
    expect(moneyState(amended, 0).key).toBe('deducted');
    expect(moneyState(approved({ objection_status: 'ACCEPTED', deducted_amount: 0, effective_amount: 0 })).key).toBe('cancelled');
  });
});

describe("the employee's actions (one primary at a time)", () => {
  it('statement in S1, acknowledge then object in S3, withdraw in S4, nothing after', () => {
    expect(employeeActions(base(), TODAY)).toEqual(['statement']);
    expect(employeeActions(approved(), TODAY)).toEqual(['acknowledge', 'object']);
    expect(employeeActions(approved({ acknowledged_at: '2026-12-12T07:00:00Z' }), TODAY)).toEqual(['object']);
    expect(employeeActions(approved({ objection_status: 'SUBMITTED' }), TODAY)).toEqual(['withdraw']);
    expect(employeeActions(approved({ objection_status: 'WITHDRAWN' }), TODAY)).toEqual([]);
    expect(employeeActions(approved({ objection_deadline: '2026-12-11' }), TODAY)).toEqual([]);
  });
  it('the banner counts a statement due or a decision not yet acknowledged', () => {
    expect(needsEmployee(base(), TODAY)).toBe(true);
    expect(needsEmployee(approved(), TODAY)).toBe(true);
    expect(needsEmployee(approved({ acknowledged_at: '2026-12-12T07:00:00Z' }), TODAY)).toBe(false);
  });
});

describe('answer form', () => {
  const objection = { penalty_amount: 6_250 };
  it('needs an outcome and reasons; amended amount strictly below the penalty', () => {
    expect(validateAnswer({ outcome: '', amount: '', reason: '' }, objection, { canAmend: true }).errors).toEqual({ outcome: 'form.required', reason: 'form.required' });
    expect(validateAnswer({ outcome: 'AMENDED', amount: '62.50', reason: 'x' }, objection, { canAmend: true }).errors.amount).toBe('obj.err.notReduced');
    expect(validateAnswer({ outcome: 'AMENDED', amount: 'abc', reason: 'x' }, objection, { canAmend: true }).errors.amount).toBe('obj.err.amount');
    expect(validateAnswer({ outcome: 'AMENDED', amount: '25', reason: ' سبب ' }, objection, { canAmend: true }).body).toEqual({
      outcome: 'AMENDED',
      reason: 'سبب',
      amended_amount: 2_500,
    });
    expect(validateAnswer({ outcome: 'AMENDED', amount: '25', reason: 'x' }, objection, { canAmend: false }).errors.outcome).toBe('obj.err.amendNeedsMoney');
    expect(validateAnswer({ outcome: 'REJECTED', amount: '', reason: 'x' }, objection, { canAmend: true }).body).toEqual({ outcome: 'REJECTED', reason: 'x', amended_amount: null });
  });
  it('text limits', () => {
    expect(textError('  ', 10)).toBe('form.required');
    expect(textError('x'.repeat(11), 10)).toBe('form.tooLong');
    expect(textError('ok', 10)).toBeNull();
  });
});
