import { describe, expect, it } from 'vitest';
import type { Settlement, SettlementPayment } from '../eosTypes';
import { EMPTY_PAYMENT, daysLate, paymentState, seePayment, seeReversal, validatePayment } from './paymentModel';

const TODAY = '2026-12-10';
const BANK = { ...EMPTY_PAYMENT, paid_on: '2026-12-09', method: 'BANK_TRANSFER' as const, reference: ' TRF-1 ' };
const settlement = (over: Partial<Settlement>) => ({ status: 'CONFIRMED', net_amount: 500_00, due_by: '2026-12-07', ...over }) as Settlement;
const payment = (over: Partial<SettlementPayment> = {}) => ({ id: 'p1', paid_on: '2026-12-09', method: 'BANK_TRANSFER', reference: 'TRF-1', method_reason: null, payee_note: null, ...over }) as SettlementPayment;

describe('the payment form', () => {
  it('a bank transfer needs its day and number; the reason of a cash payment is not sent with it', () => {
    expect(validatePayment(EMPTY_PAYMENT, TODAY).errors).toEqual({ paid_on: 'form.required', method: 'form.required' });
    expect(validatePayment({ ...BANK, reference: '  ', paid_on: '2026-12-11' }, TODAY).errors).toEqual({ paid_on: 'payment.error.FUTURE_DATE', reference: 'payment.error.REFERENCE_REQUIRED' });
    expect(validatePayment({ ...BANK, method_reason: 'typed before the method changed' }, TODAY).body).toEqual({ paid_on: '2026-12-09', method: 'BANK_TRANSFER', reference: 'TRF-1', method_reason: null, payee_note: null });
  });

  it('cash needs a reason of 10 to 300 characters and no number', () => {
    const cash = { ...EMPTY_PAYMENT, paid_on: TODAY, method: 'CASH' as const };
    expect(validatePayment(cash, TODAY).errors).toEqual({ method_reason: 'payment.error.METHOD_REASON_REQUIRED' });
    expect(validatePayment({ ...cash, method_reason: 'too short' }, TODAY).errors).toEqual({ method_reason: 'payment.error.reasonShort' });
    expect(validatePayment({ ...cash, method_reason: 'x'.repeat(301), payee_note: 'n'.repeat(301), reference: 'r'.repeat(61) }, TODAY).errors).toEqual({ method_reason: 'form.tooLong', payee_note: 'form.tooLong', reference: 'form.tooLong' });
    expect(validatePayment({ ...cash, method_reason: 'لا حساب بنكي له' }, TODAY).body).toMatchObject({ method: 'CASH', reference: null, method_reason: 'لا حساب بنكي له' });
  });
});

describe('where the payment stands', () => {
  it('is said of a confirmed settlement only', () => {
    expect(paymentState(settlement({ status: 'PENDING_APPROVAL' }))).toBe('none');
    expect(paymentState(settlement({}))).toBe('unpaid');
    expect(paymentState(settlement({ payment: payment() }))).toBe('paid');
    expect(paymentState(settlement({ net_amount: -1 }))).toBe('nothing');
  });

  it('is late from the day after the last day, and only while something is to be paid', () => {
    expect(daysLate(settlement({}), '2026-12-07')).toBe(0);
    expect(daysLate(settlement({}), '2026-12-08')).toBe(1);
    expect(daysLate(settlement({ status: 'DRAFT' }), TODAY)).toBe(3);
    for (const over of [{ payment: payment() }, { net_amount: 0 }, { status: 'CANCELLED' as const }, { due_by: undefined }]) expect(daysLate(settlement(over), TODAY)).toBe(0);
  });
});

describe('after a lost answer', () => {
  const sent = validatePayment(BANK, TODAY).body!;
  const reversal = { id: 'r1', payment: payment(), reason: 'wrong date typed', reversed_by_membership_id: 'm', reversed_at: '' };

  it('tells a recorded payment, as sent or not, from none and from one that was taken back since', () => {
    expect(seePayment(settlement({ payment: payment() }), sent, 0)).toEqual({ kind: 'saved', same: true });
    expect(seePayment(settlement({ payment: payment({ payee_note: 'other' }) }), sent, 0)).toEqual({ kind: 'saved', same: false });
    expect(seePayment(settlement({}), sent, 0)).toEqual({ kind: 'notSaved' });
    expect(seePayment(settlement({ payment_reversals: [reversal] }), sent, 1)).toEqual({ kind: 'notSaved' });
    expect(seePayment(settlement({ payment_reversals: [reversal] }), sent, 0)).toEqual({ kind: 'takenBack' });
  });

  it('finds the reversal of this payment and compares its reason', () => {
    expect(seeReversal(settlement({ payment_reversals: [reversal] }), 'p1', 'wrong date typed')).toEqual({ kind: 'saved', same: true });
    expect(seeReversal(settlement({ payment_reversals: [reversal] }), 'p1', 'another reason')).toEqual({ kind: 'saved', same: false });
    expect(seeReversal(settlement({ payment_reversals: [reversal], payment: payment({ id: 'p2' }) }), 'p2', 'wrong date typed')).toEqual({ kind: 'notSaved' });
  });
});
