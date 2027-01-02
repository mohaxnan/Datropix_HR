import { describe, expect, it } from 'vitest';
import { readRosterLink, readSheetQuery, TIME_PATHS } from '../paths';
import {
  acceptNeedsReason,
  actionsOf,
  differenceProposal,
  isBulkRow,
  minutesProblem,
  missingPunches,
  offerDiffers,
  offeredOf,
  opinionsFor,
  outIsNextDay,
  reasonProblem,
  timeProblems,
  toDecision,
  unsetPolicies,
} from './sheetModel';
import type { SheetItem, SheetItemType, SheetPolicy } from './sheetTypes';

const ALL = { punch: true, leave: true, roster: true, own: false };
const NONE = { punch: false, leave: false, roster: false, own: false };
const ID = '0c000000-0000-4000-8000-000000000002';

function row(type: SheetItemType, extra: Partial<SheetItem> = {}): SheetItem {
  return {
    type,
    group: type === 'POLICY' ? 'POLICY' : 'DECIDE',
    state: type === 'POLICY' ? 'SETTLED' : 'OPEN',
    must_decide: false,
    own_record: false,
    employee: { id: ID, employee_code: 'E1002', full_name_ar: 'سارة', full_name_en: 'Sara' },
    work_date: '2026-11-08',
    facts_key: 'facts-1',
    day_status: type === 'ABSENCE' ? 'ABSENT' : 'PRESENT',
    check_in: null,
    check_out: null,
    shift_id: null,
    // A row of the policy has minutes, unless a short absence settled the day.
    late_minutes: type === 'POLICY' ? 30 : 0,
    early_leave_minutes: 0,
    short_minutes: 0,
    deducted_minutes: 0,
    overtime: null,
    correction: null,
    leave: null,
    opinion: null,
    decision: null,
    day_changed: false,
    ...extra,
  };
}
const overtime = (minutes: number, accepted_by_pattern = false) => ({ minutes, accepted_by_pattern, over_cap_minutes: 0, accepted_this_year_minutes: 0 });

describe('the actions of a row (spec §5)', () => {
  it('puts the main action first', () => {
    expect(actionsOf(row('ABSENCE'), ALL)).toEqual(['CONFIRM_ABSENCE', 'COMPLETE_TIME', 'RECORD_LEAVE', 'EXCUSE']);
    // A day with a leave, or one that does not count as attended, cannot be settled as not worked.
    expect(actionsOf(row('MISSING_PUNCH', { day_status: 'PRESENT' }), ALL)).toEqual(['COMPLETE_TIME', 'KEEP', 'NOT_WORKED']);
    expect(actionsOf(row('MISSING_PUNCH', { day_status: 'ABSENT' }), ALL)).toEqual(['COMPLETE_TIME', 'KEEP']);
    expect(actionsOf(row('OVERTIME', { overtime: overtime(120) }), ALL)).toEqual(['ACCEPT', 'ACCEPT_PART', 'REFUSE']);
    expect(actionsOf(row('NO_PATTERN'), ALL)).toEqual(['SET_PATTERN', 'NOT_A_WORK_DAY']);
    expect(actionsOf(row('POLICY'), ALL)).toEqual(['WAIVE']);
  });

  it('offers nothing on a day an approved short absence settled (T-0207)', () => {
    const settled = row('POLICY', { late_minutes: 0, excused_minutes: 60 });
    expect(actionsOf(settled, ALL)).toEqual([]);
    expect(isBulkRow(settled)).toBe(false);
  });

  it('on a day exempt from deductions only the facts can be put right, and nothing goes in bulk (T-0284)', () => {
    const exempt = { deduction_exempt: true, state: 'SETTLED' as const };
    expect(actionsOf(row('ABSENCE', exempt), ALL)).toEqual(['COMPLETE_TIME', 'RECORD_LEAVE']);
    expect(actionsOf(row('MISSING_PUNCH', exempt), ALL)).toEqual(['COMPLETE_TIME']);
    expect(actionsOf(row('POLICY', exempt), ALL)).toEqual([]);
    expect(actionsOf(row('ABSENCE', { deduction_exempt: true, state: 'DECIDED' }), ALL)).toEqual(['UNDO']);
    expect((['ABSENCE', 'MISSING_PUNCH', 'POLICY'] as const).some((type) => isBulkRow(row(type, exempt)))).toBe(false);
    // His overtime and a leave that waits are decided as on every day.
    expect(actionsOf(row('OVERTIME', { deduction_exempt: true, overtime: overtime(60) }), ALL)).toContain('ACCEPT');
    expect(isBulkRow(row('OVERTIME', { deduction_exempt: true, overtime: overtime(60) }))).toBe(true);
    expect(actionsOf(row('LEAVE_PENDING', { deduction_exempt: true }), ALL)).toEqual(['CONFIRM_ABSENCE']);
  });

  it('leaves out what another permission is needed for', () => {
    expect(actionsOf(row('ABSENCE'), NONE)).toEqual(['CONFIRM_ABSENCE', 'EXCUSE']);
    expect(actionsOf(row('MISSING_PUNCH', { day_status: 'PRESENT' }), NONE)).toEqual(['KEEP', 'NOT_WORKED']);
    expect(actionsOf(row('NO_PATTERN'), NONE)).toEqual(['NOT_A_WORK_DAY']);
  });

  it('opens a request only when there is one to open', () => {
    const correction = { id: ID, approval_request_id: ID, check_in_at: null, check_out_at: null };
    expect(actionsOf(row('CORRECTION_PENDING', { correction }), ALL)).toEqual(['OPEN_REQUEST']);
    expect(actionsOf(row('CORRECTION_PENDING', { correction: { ...correction, approval_request_id: null } }), ALL)).toEqual([]);
    const leave = { leave_request_id: ID, approval_request_id: ID, leave_type_code: 'ANNUAL' };
    expect(actionsOf(row('LEAVE_PENDING', { leave }), ALL)).toEqual(['OPEN_REQUEST', 'CONFIRM_ABSENCE']);
  });

  it('lets hours the pattern accepted only be refused, a decided row only be undone, and the own record alone', () => {
    expect(actionsOf(row('OVERTIME', { state: 'SETTLED', overtime: overtime(60, true) }), ALL)).toEqual(['REFUSE']);
    expect(actionsOf(row('ABSENCE', { state: 'DECIDED' }), ALL)).toEqual(['UNDO']);
    expect(actionsOf(row('ABSENCE', { own_record: true }), ALL)).toEqual([]);
    // The account owner decides his own (spec §2), one row at a time.
    expect(actionsOf(row('ABSENCE', { own_record: true }), { ...ALL, own: true })[0]).toBe('CONFIRM_ABSENCE');
    expect(isBulkRow(row('ABSENCE', { own_record: true }))).toBe(false);
    expect(opinionsFor(row('ABSENCE', { own_record: true }))).toBeNull();
  });

  it('never offers a leave, a correction or a day without a pattern in bulk', () => {
    expect((['ABSENCE', 'MISSING_PUNCH', 'OVERTIME', 'POLICY'] as const).every((type) => isBulkRow(row(type)))).toBe(true);
    expect((['LEAVE_PENDING', 'CORRECTION_PENDING', 'NO_PATTERN'] as const).some((type) => isBulkRow(row(type)))).toBe(false);
  });
});

describe('what is sent', () => {
  it('sends the facts the reader saw, all computed minutes by default, and a trimmed reason', () => {
    expect(toDecision(row('ABSENCE'), 'CONFIRM_ABSENCE')).toEqual({
      employee_id: ID,
      work_date: '2026-11-08',
      decision: 'CONFIRMED',
      facts_key: 'facts-1',
    });
    const item = row('OVERTIME', { overtime: overtime(120) });
    expect(toDecision(item, 'ACCEPT')).toMatchObject({ decision: 'ACCEPTED', accepted_minutes: 120 });
    expect(toDecision(item, 'ACCEPT_PART', { minutes: 45, reason: '  Half only ' })).toMatchObject({ accepted_minutes: 45, reason: 'Half only' });
    expect(toDecision(item, 'REFUSE', { reason: 'Not assigned' })).not.toHaveProperty('accepted_minutes');
  });

  it('"accept" sends the offer of an approved overtime request, alone and in bulk (T-0207)', () => {
    const asked = row('OVERTIME', { overtime: { ...overtime(120), requested_minutes: 60, offered_minutes: 60 } });
    expect(toDecision(asked, 'ACCEPT')).toMatchObject({ decision: 'ACCEPTED', accepted_minutes: 60 });
    expect(toDecision(asked, 'ACCEPT', { reason: '' })).not.toHaveProperty('reason');
    expect(offerDiffers(asked)).toBe(true);
    expect(acceptNeedsReason(asked, 60)).toBe(false);
    expect(acceptNeedsReason(asked, 120)).toBe(true);
    expect(acceptNeedsReason(asked, 30)).toBe(true);
    // Worked less than approved: the offer is all that was worked.
    const less = row('OVERTIME', { overtime: { ...overtime(45), requested_minutes: 60, offered_minutes: 45 } });
    expect(offerDiffers(less)).toBe(false);
    expect(toDecision(less, 'ACCEPT')).toMatchObject({ accepted_minutes: 45 });
    // A server that does not send the offer yet: all of them, as before.
    expect(offeredOf(row('OVERTIME', { overtime: overtime(90) }))).toBe(90);
    expect(offeredOf(row('ABSENCE'))).toBe(0);
  });

  it('a difference proposes the smaller of the waiting and the approved minutes, or the waiting ones (T-0207)', () => {
    expect(differenceProposal({ overtime_waiting_minutes: 120, overtime_requested_minutes: 60 })).toBe(60);
    expect(differenceProposal({ overtime_waiting_minutes: 30, overtime_requested_minutes: 60 })).toBe(30);
    expect(differenceProposal({ overtime_waiting_minutes: 120, overtime_requested_minutes: null })).toBe(120);
    expect(differenceProposal({ overtime_waiting_minutes: 120 })).toBe(120);
  });

  it('checks reasons and minutes as the server does', () => {
    expect(reasonProblem('  ')).toBe('form.reasonRequired');
    expect(reasonProblem('ab')).toBe('form.reasonLength');
    expect(reasonProblem('x'.repeat(301))).toBe('form.reasonLength');
    expect(reasonProblem('عذر')).toBeNull();
    expect(minutesProblem('0', 60)).not.toBeNull();
    expect(minutesProblem('61', 60)).not.toBeNull();
    expect(minutesProblem('1.5', 60)).not.toBeNull();
    expect(minutesProblem('60', 60)).toBeNull();
  });
});

describe('the missing time', () => {
  const onlyIn = row('MISSING_PUNCH', { check_in: '2026-11-08T05:02:00Z' });

  it('records only the punch that is missing, with the reason as its note', () => {
    expect(timeProblems(onlyIn, { in: '', out: '' })).toEqual({ out: 'form.timeRequired' });
    expect(missingPunches(onlyIn, { in: '', out: '17:00' }, ' Device was off ')).toEqual([
      { employee_id: ID, punched_at: '2026-11-08T17:00:00+03:00', direction: 'OUT', note: 'Device was off' },
    ]);
  });

  it('puts a check-out at or before the check-in on the next day', () => {
    const night = row('MISSING_PUNCH', { check_in: '2026-11-08T19:00:00Z' });
    expect(outIsNextDay(night, { in: '', out: '06:00' })).toBe(true);
    expect(missingPunches(night, { in: '', out: '06:00' }, 'Night')[0]!.punched_at).toBe('2026-11-09T06:00:00+03:00');
    expect(outIsNextDay(onlyIn, { in: '', out: '17:00' })).toBe(false);
  });

  it('refuses a check-in after the known check-out', () => {
    const onlyOut = row('MISSING_PUNCH', { check_out: '2026-11-08T14:00:00Z' });
    expect(timeProblems(onlyOut, { in: '17:30', out: '' })).toEqual({ in: 'form.inAfterOut' });
    expect(timeProblems(onlyOut, { in: '08:00', out: '' })).toEqual({});
  });

  it('asks for both times of an absent day', () => {
    expect(timeProblems(row('ABSENCE'), { in: '08:00', out: '' })).toEqual({ out: 'form.timeRequired' });
    expect(missingPunches(row('ABSENCE'), { in: '08:00', out: '17:00' }, 'Forgot').map((punch) => punch.direction)).toEqual(['IN', 'OUT']);
  });
});

describe('policy and links', () => {
  it('names the policies the company has not chosen', () => {
    const policy = { early_leave_deduction: 'UNSET', short_hours_deduction: 'NONE', missing_punch_deduction: 'UNSET' } as SheetPolicy;
    expect(unsetPolicies(policy)).toEqual(['early', 'punch']);
  });

  it('keeps only a valid entity and month of the address', () => {
    expect(readSheetQuery(`?entity=${ID}&month=2026-11`)).toEqual({ entity: ID, group: null, month: '2026-11' });
    expect(readSheetQuery(`?entity=${ID}&group=${ID}&month=2026-11`).group).toBe(ID);
    expect(readSheetQuery('?entity=1&month=2026-13')).toEqual({ entity: null, group: null, month: null });
    expect(TIME_PATHS.sheet(ID, '2026-11')).toBe(`/time/sheet?entity=${ID}&month=2026-11`);
    expect(TIME_PATHS.sheet(ID, '2026-11', ID)).toBe(`/time/sheet?entity=${ID}&group=${ID}&month=2026-11`);
    expect(TIME_PATHS.sheet()).toBe('/time/sheet');
  });

  it('opens the roster on the day and the person', () => {
    const link = TIME_PATHS.rosterForPerson('2026-11-08', 'E1002');
    expect(readRosterLink(link.slice(link.indexOf('?')))).toEqual({ date: '2026-11-08', q: 'E1002' });
    expect(readRosterLink('?date=2026-02-31')).toEqual({ date: null, q: '' });
  });
});
