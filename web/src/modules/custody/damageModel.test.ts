import { describe, expect, it } from 'vitest';
import { refusalOf, serverFieldError } from './custodyModel';
import type { Assignment, DamageCase } from './custodyTypes';
import { damageStageOf, needsDamageCase, validateAnswer, validateDecision, validateFacts, validateObjection, validatePayment, validateTold } from './damageModel';

// Damage cases (T-0154 B3): when one is needed, where it stands, and what is sent.

const returned = (over: Partial<Assignment>) => ({ status: 'RETURNED', condition_in: 'GOOD', accessories_missing: [], damage_case: null, ...over }) as Assignment;
const charge = (over: Partial<DamageCase>) => ({ status: 'CHARGED', objection: null, may_object: false, told_on: '2026-12-10', ...over }) as DamageCase;

describe('a damage case', () => {
  it('is for an item returned damaged, lost or incomplete, once', () => {
    expect(needsDamageCase(returned({}))).toBe(false);
    expect(needsDamageCase(returned({ condition_in: 'DAMAGED' }))).toBe(true);
    expect(needsDamageCase(returned({ condition_in: 'LOST' }))).toBe(true);
    expect(needsDamageCase(returned({ accessories_missing: ['Charger'] }))).toBe(true);
    expect(needsDamageCase(returned({ condition_in: 'LOST', damage_case: { id: 'c', status: 'OPEN' } }))).toBe(false);
    expect(needsDamageCase(returned({ status: 'OPEN', condition_in: null }))).toBe(false);
  });

  it('stands where the decision and the objection put it', () => {
    const objection = { status: 'SUBMITTED', text: 'x', submitted_at: '', answered_at: null, answer_reason: null } as const;
    expect(damageStageOf(charge({ status: 'OPEN' }))).toBe('UNDECIDED');
    expect(damageStageOf(charge({ may_object: true }))).toBe('CAN_OBJECT');
    // Not told: the server already says he may object, but no time runs.
    expect(damageStageOf(charge({ may_object: true, told_on: null }))).toBe('NOT_TOLD');
    expect(damageStageOf(charge({ objection }))).toBe('OBJECTED');
    expect(damageStageOf(charge({ objection: { ...objection, status: 'REJECTED' } }))).toBe('DUE');
    // Let go while the objection waited: the case is closed, nobody is asked for an answer.
    expect(damageStageOf(charge({ status: 'WAIVED', objection }))).toBe('WAIVED');
  });
});

describe('what is sent', () => {
  it('the facts: a description of ten characters and an exact amount', () => {
    expect(validateFacts({ description: 'Too short', estimated_cost: '0' })).toEqual({
      errors: { description: 'damage.error.short', estimated_cost: 'damage.error.amount' },
      body: null,
    });
    expect(validateFacts({ description: '  The screen is broken ', estimated_cost: '١٢٠٠٫٥٠' }).body).toEqual({ description: 'The screen is broken', estimated_cost: 120_050 });
  });

  it('the decision: an amount up to the cost, and none without a charge', () => {
    expect(validateDecision({ choice: '', amount: '', reason: '' }, 100).errors).toEqual({ choice: 'damage.error.choose', reason: 'form.required' });
    expect(validateDecision({ choice: 'PAYROLL', amount: '1.01', reason: 'r' }, 100).errors).toEqual({ amount: 'damage.error.aboveCost' });
    expect(validateDecision({ choice: 'DIRECT', amount: '1', reason: 'r' }, 100).body).toEqual({ outcome: 'CHARGE', charge_amount: 100, recovery: 'DIRECT', reason: 'r' });
    // An amount typed before the choice changed is not sent.
    expect(validateDecision({ choice: 'NO_CHARGE', amount: '1', reason: 'r' }, 100).body).toEqual({ outcome: 'NO_CHARGE', reason: 'r' });
  });

  it('the objection, its answer, and the payment of the whole rest', () => {
    expect(validateObjection('  ').errors).toEqual({ text: 'form.required' });
    expect(validateAnswer({ outcome: 'REDUCED', amount: '1', reason: 'r' }, 100).errors).toEqual({ amount: 'damage.error.notReduced' });
    expect(validateAnswer({ outcome: 'REDUCED', amount: '0.99', reason: 'r' }, 100).body).toEqual({ outcome: 'REDUCED', amount: 99, reason: 'r' });
    expect(validateAnswer({ outcome: 'REJECTED', amount: '5', reason: 'r' }, 100).body).toEqual({ outcome: 'REJECTED', reason: 'r' });
    const now = { remaining: 45_000, today: '2026-12-17' };
    expect(validatePayment({ paid_on: '2026-12-18', reference: '' }, now).errors).toEqual({ paid_on: 'error.future' });
    expect(validatePayment({ paid_on: '2026-12-17', reference: ' TR-1 ' }, now).body).toEqual({ amount: 45_000, paid_on: '2026-12-17', reference: 'TR-1' });
  });

  it('that he was told: the day and the way, neither filled in nor in the future', () => {
    expect(validateTold({ told_on: '', told_via: '' }, '2026-12-17').errors).toEqual({ told_on: 'form.required', told_via: 'damage.error.choose' });
    expect(validateTold({ told_on: '2026-12-18', told_via: 'EMAIL' }, '2026-12-17').errors).toEqual({ told_on: 'error.future' });
    expect(validateTold({ told_on: '2026-12-17', told_via: 'EMAIL' }, '2026-12-17').body).toEqual({ told_on: '2026-12-17', told_via: 'EMAIL' });
  });

  it('the refusals of the server have words of their own', () => {
    const of = (field: string, code: string) => refusalOf([{ field, code }]);
    expect(of('status', 'DECIDER_CANNOT_ANSWER')).toBe('decider');
    expect(of('objection_deadline', 'OBJECTION_DEADLINE_PASSED')).toBe('objectionLate');
    expect(of('told_on', 'ALREADY_TOLD')).toBe('toldAlready');
    expect(serverFieldError({ field: 'told_on', code: 'BEFORE_DECISION' })).toEqual({ field: 'told_on', key: 'damage.error.toldBeforeDecision' });
    expect(of('amount', 'STALE')).toBe('amountMoved');
    expect(of('outstanding', 'DAMAGE_CASE_OPEN')).toBe('damageOpen');
    expect(serverFieldError({ field: 'estimated_cost', code: 'OUT_OF_RANGE' })).toEqual({ field: 'estimated_cost', key: 'damage.error.amount' });
    expect(serverFieldError({ field: 'return_months', code: 'OUT_OF_RANGE' })).toEqual({ field: 'return_months', key: 'error.months' });
  });
});
