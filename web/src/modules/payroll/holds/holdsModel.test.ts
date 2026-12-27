import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createI18n } from '@/app/i18n';
import { registerPayrollStrings } from '../usePayrollTranslation';
import {
  EXCLUSION_REASONS,
  emptyHold,
  exclusionFixOf,
  exclusionsProblemOf,
  holdServerErrors,
  parseHoldShare,
  releaseBlockedKey,
  releaseServerErrors,
  totalOf,
  validateHold,
  validateRelease,
} from './holdsModel';

const filled = { ...emptyHold('2027-01'), reference: ' 44/1447 ', debt_kind: 'OTHER' as const, share: '25', reason: 'Court order of the enforcement court' };
const failure = (code: string, details: Array<{ field: string; code: string }>) => ({ code, details });

describe('the hold form (as holds.rs checks it)', () => {
  it('a share is above 0 and up to 100 %, two decimals at most, in any digits', () => {
    expect(parseHoldShare('25')).toBe(2500);
    expect(parseHoldShare('33.33')).toBe(3333);
    expect(parseHoldShare('٥٠٪')).toBe(5000);
    expect(parseHoldShare('100')).toBe(10_000);
    expect(parseHoldShare('0.01')).toBe(1);
    for (const wrong of ['0', '100.01', '101', '1.234', '-5', 'abc', '']) expect(parseHoldShare(wrong), wrong).toBeNull();
  });

  it('sends COURT_ORDER, the trimmed reference, the debt kind and exactly one of share and amount', () => {
    expect(validateHold(filled).body).toEqual({
      reason_code: 'COURT_ORDER',
      document_reference: '44/1447',
      debt_kind: 'OTHER',
      from_month: '2027-01',
      share_bp: 2500,
      reason: 'Court order of the enforcement court',
    });
    const amount = validateHold({ ...filled, unit: 'AMOUNT', amount: '1500', share: '25' }).body!;
    expect(amount.month_amount).toBe(150_000);
    expect(amount).not.toHaveProperty('share_bp');
  });

  it('names every missing or wrong field', () => {
    expect(validateHold(emptyHold('')).errors).toEqual({
      reference: 'form.required',
      debt_kind: 'holds.error.debtKind',
      from_month: 'form.required',
      share: 'form.required',
      reason: 'form.required',
    });
    expect(validateHold({ ...filled, reference: 'x'.repeat(121), from_month: '2027-13', share: '120', reason: 'short' }).errors).toEqual({
      reference: 'holds.error.referenceTooLong',
      from_month: 'holds.error.month',
      share: 'holds.error.share',
      reason: 'holds.error.reasonLength',
    });
    expect(validateHold({ ...filled, unit: 'AMOUNT', amount: '0' }).errors).toEqual({ amount: 'form.amount' });
  });

  it('gives every server refusal of a new hold its sentence or its field', () => {
    const one = (field: string, code: string, status = 'VALIDATION_FAILED') => holdServerErrors(failure(status, [{ field, code }]));
    expect(one('from_month', 'INVALID_FORMAT').errors).toEqual({ from_month: 'holds.error.month' });
    expect(one('document_reference', 'REQUIRED').errors).toEqual({ reference: 'form.required' });
    expect(one('document_reference', 'TOO_LONG').errors).toEqual({ reference: 'holds.error.referenceTooLong' });
    expect(one('share_bp', 'OUT_OF_RANGE').errors).toEqual({ share: 'holds.error.share' });
    expect(one('month_amount', 'ONE_OF_TWO').errors).toEqual({ amount: 'holds.error.oneOfTwo' });
    expect(one('month_amount', 'OUT_OF_RANGE').errors).toEqual({ amount: 'holds.error.amountRange' });
    expect(one('reason', 'LENGTH').errors).toEqual({ reason: 'holds.error.reasonLength' });
    expect(one('from_month', 'MONTH_SENT', 'CONFLICT').errors).toEqual({ from_month: 'holds.error.monthSent' });
    expect(one('employee_id', 'OWN_PAYSLIP', 'FORBIDDEN').whole).toBe('holds.error.own');
    expect(one('employee_id', 'ALREADY_HELD', 'CONFLICT').whole).toBe('holds.error.alreadyHeld');
    expect(holdServerErrors(failure('NOT_FOUND', [])).whole).toBe('holds.error.employeeNotFound');
  });
});

describe('the release (as holds.rs checks it)', () => {
  const reason = 'The court lifted the order';
  it('a plain release never sends a cancel reference; giving back needs one', () => {
    expect(validateRelease({ mode: 'STOP', cancel_reference: 'x', reason }).body).toEqual({ reason, give_back: false });
    expect(validateRelease({ mode: 'GIVE_BACK', cancel_reference: '  ', reason }).errors).toEqual({ cancel_reference: 'form.required' });
    expect(validateRelease({ mode: 'GIVE_BACK', cancel_reference: ' 9/1448 ', reason }).body).toEqual({ reason, give_back: true, cancel_reference: '9/1448' });
    expect(validateRelease({ mode: 'STOP', cancel_reference: '', reason: 'no' }).errors).toEqual({ reason: 'holds.error.reasonLength' });
  });

  it('gives every server refusal of a release its sentence or its field', () => {
    const one = (field: string, code: string, status = 'CONFLICT') => releaseServerErrors(failure(status, [{ field, code }]));
    expect(one('reason', 'LENGTH', 'VALIDATION_FAILED').errors).toEqual({ reason: 'holds.error.reasonLength' });
    expect(one('cancel_reference', 'REQUIRED', 'VALIDATION_FAILED').errors).toEqual({ cancel_reference: 'form.required' });
    expect(one('cancel_reference', 'TOO_LONG', 'VALIDATION_FAILED').errors).toEqual({ cancel_reference: 'holds.error.referenceTooLong' });
    expect(one('cancel_reference', 'NOT_ALLOWED', 'VALIDATION_FAILED').errors).toEqual({ cancel_reference: 'holds.error.cancelNotAllowed' });
    expect(one('employee_id', 'OWN_PAYSLIP', 'FORBIDDEN').whole).toBe('holds.error.ownRelease');
    expect(one('status', 'ALREADY_RELEASED').whole).toBe('holds.error.alreadyReleased');
    expect(one('status', 'HELD_RUN_SENT').whole).toBe('holds.error.heldRunSent');
    expect(one('status', 'TOO_MANY_CORRECTIONS').whole).toBe('holds.error.tooManyCorrections');
    expect(releaseServerErrors(failure('NOT_FOUND', [])).whole).toBe('holds.error.holdNotFound');
  });

  it('every sentence the screen may show exists in Arabic and English', () => {
    const i18n = createI18n();
    registerPayrollStrings(i18n);
    const keys = [
      'holds.error.employeeNotFound', 'holds.error.own', 'holds.error.alreadyHeld', 'holds.error.monthSent', 'holds.error.month',
      'holds.error.share', 'holds.error.oneOfTwo', 'holds.error.amountRange', 'holds.error.reasonLength', 'holds.error.debtKind',
      'holds.error.holdNotFound', 'holds.error.ownRelease', 'holds.error.alreadyReleased', 'holds.error.heldRunSent',
      'holds.error.tooManyCorrections', 'holds.error.cancelNotAllowed', 'holds.error.referenceTooLong', 'warning.SALARY_HOLD_LIMITED',
      'holds.release.reading', 'holds.release.unread', 'holds.release.retry', 'holds.release.asNow', 'holds.release.toMonth',
      'holds.release.noneSent', 'holds.release.stopsFrom', 'holds.release.paidIn', 'holds.release.paidInNext', 'holds.release.blocked',
      'holds.release.blockedCorrections', 'holds.release.blockedOther', 'exclusions.givenBack', 'exclusions.givenBackHint',
      'exclusions.heldNothing',
      'holds.release.staysHeld', 'holds.release.willGiveBack', 'holds.release.noneToGiveBack', 'holds.release.willRecalculate',
      'holds.release.nothingHeld', 'holds.onPayslip', 'exclusions.held',
      ...EXCLUSION_REASONS.flatMap((reason) => [`exclusions.reason.${reason}`, `exclusions.explain.${reason}`]),
    ];
    for (const locale of ['ar', 'en'] as const) {
      for (const key of keys) expect(i18n.exists(`payroll:${key}`, { lng: locale }), `${locale} ${key}`).toBe(true);
    }
    // The Arabic copy is Arabic, not an English fallback.
    for (const key of keys) expect(i18n.t(`payroll:${key}`, { lng: 'ar' }), key).toMatch(/[\u0600-\u06FF]/);
  });
});

describe('what a release would do', () => {
  // The months and what happens to each come from the server's preview (u811-16); the screen only adds them up.
  it('says each reason the preview gives for a refused release in its own sentence (#842)', () => {
    expect(releaseBlockedKey('HELD_RUN_SENT')).toBe('holds.release.blocked');
    expect(releaseBlockedKey('TOO_MANY_CORRECTIONS')).toBe('holds.release.blockedCorrections');
    // A code this screen does not know: a general sentence, not the advice of another code (u859-3).
    expect(releaseBlockedKey('SOMETHING_NEW')).toBe('holds.release.blockedOther');
  });

  it('adds up the months of a list', () => {
    expect(totalOf([])).toBe(0);
    expect(totalOf([{ amount: 100 }, { amount: 250 }])).toBe(350);
  });
});

describe('left-out people', () => {
  it('leads each reason to where it is put right, as far as the reader may go', () => {
    const all = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);
    const payrollOnly = grantedPermissions([PERMISSION.payrollRunRead]);
    expect(exclusionFixOf('SALARY_HELD', 'e1', 'r1', all)).toEqual({ href: '/people/employees/e1?tab=pay', label: 'hold' });
    expect(exclusionFixOf('NO_CONTRACT', 'e1', 'r1', all)).toEqual({ href: '/people/employees/e1?tab=contract', label: 'contract' });
    expect(exclusionFixOf('CONTRACT_ENDED', 'e1', 'r1', all)?.label).toBe('contract');
    expect(exclusionFixOf('NET_NEGATIVE', 'e1', 'r1', payrollOnly)).toEqual({ href: '/payroll/runs/r1/payslips/e1', label: 'payslip' });
    expect(exclusionFixOf('NET_ZERO', 'e1', 'r1', payrollOnly)?.label).toBe('payslip');
    expect(exclusionFixOf('SALARY_HELD', 'e1', 'r1', payrollOnly)).toBeNull();
    expect(exclusionFixOf('NO_CONTRACT', 'e1', 'r1', payrollOnly)).toBeNull();
  });

  it('a refusal hides the list; a run not calculated is said by the run page itself', () => {
    expect(exclusionsProblemOf({ kind: 'denied', code: 'FORBIDDEN', requestId: null, details: [] })).toBe('hidden');
    expect(exclusionsProblemOf({ kind: 'error', code: 'NOT_FOUND', requestId: null, details: [] })).toBe('notFound');
    expect(exclusionsProblemOf({ kind: 'error', code: 'CONFLICT', requestId: null, details: [{ field: 'status', code: 'NOT_CALCULATED' }] })).toBe('notCalculated');
    expect(exclusionsProblemOf({ kind: 'error', code: 'NETWORK', requestId: null, details: [] })).toBe('failed');
  });
});
