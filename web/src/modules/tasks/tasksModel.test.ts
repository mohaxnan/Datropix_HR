import { describe, expect, it } from 'vitest';
import {
  DEFAULT_FILTERS,
  activeFilterCount,
  emptyTaskValues,
  filtersToSearch,
  formatBadge,
  isRecentlyDone,
  mayEditComment,
  mentionQuery,
  mentionsInText,
  moveOutcome,
  moveTargets,
  parseFilters,
  reasonError,
  recordHref,
  reminderBlockedHours,
  saudiInstant,
  titleKeyOf,
  toListQuery,
  validateNewTask,
} from './tasksModel';

const TODAY = '2026-12-13';
const ME = '44444444-4444-4444-8444-444444444444';

describe('list filters', () => {
  it('round-trips the URL and leaves defaults out', () => {
    expect(filtersToSearch(DEFAULT_FILTERS)).toBe('');
    const filters = { ...DEFAULT_FILTERS, tab: 'ALL' as const, layout: 'board' as const, due: 'OVERDUE' as const, pool: true, q: ' TSK-2026 ' };
    const search = filtersToSearch(filters);
    expect(search).toBe('?tab=all&view=board&q=TSK-2026&due=OVERDUE&pool=1');
    expect(parseFilters(search)).toEqual({ ...filters, q: 'TSK-2026' });
  });

  it('drops unknown values and bad ids from a hand-edited URL', () => {
    const parsed = parseFilters('?tab=nope&state=LOST&source=LOAN&subject=not-a-uuid');
    expect(parsed.tab).toBe('MINE');
    expect(parsed.state).toBeNull();
    expect(parsed.source).toBe('LOAN');
    expect(parsed.subject).toBeNull();
    expect(activeFilterCount(parsed)).toBe(1);
  });

  it('sends the assignee filter only outside «مهامي»', () => {
    const assignee = '55555555-5555-4555-8555-555555555555';
    expect(toListQuery({ ...DEFAULT_FILTERS, assignee }).assignee_membership_id).toBeUndefined();
    expect(toListQuery({ ...DEFAULT_FILTERS, tab: 'GIVEN', assignee }).assignee_membership_id).toBe(assignee);
    expect(toListQuery({ ...DEFAULT_FILTERS, pool: true }).pool_only).toBe(true);
  });
});

describe('board moves (spec 11 §2)', () => {
  const base = { state: 'OPEN' as const, proof_mode: 'SELF' as const, checklist_total: 0, checklist_done: 0 };
  it('refuses «منجزة» for a record-proven task (Rule P) and for a checklist task', () => {
    expect(moveOutcome({ ...base, proof_mode: 'RECORD' }, 'DONE')).toEqual({ kind: 'refused', reason: 'needs_proof' });
    expect(moveOutcome({ ...base, proof_mode: 'CHECKLIST' }, 'DONE')).toEqual({ kind: 'refused', reason: 'needs_checklist' });
  });
  it('maps the other columns to start / wait / done (asking when items are unticked)', () => {
    expect(moveOutcome(base, 'IN_PROGRESS')).toEqual({ kind: 'start' });
    expect(moveOutcome(base, 'WAITING')).toEqual({ kind: 'wait' });
    expect(moveOutcome({ ...base, checklist_total: 2, checklist_done: 1 }, 'DONE')).toEqual({ kind: 'done', confirmUnticked: true });
    expect(moveOutcome(base, 'OPEN')).toEqual({ kind: 'none' });
    expect(moveOutcome({ ...base, state: 'DONE' }, 'IN_PROGRESS')).toEqual({ kind: 'refused', reason: 'not_allowed' });
  });
  it('offers the same targets in the «نقل إلى» menu', () => {
    expect(moveTargets(base)).toEqual(['IN_PROGRESS', 'WAITING', 'DONE']);
    expect(moveTargets({ ...base, state: 'DONE' })).toEqual([]);
  });
  it('keeps DONE cards for 14 days', () => {
    const now = Date.parse('2026-12-13T12:00:00Z');
    expect(isRecentlyDone({ state: 'DONE', updated_at: '2026-12-01T12:00:00Z' }, now)).toBe(true);
    expect(isRecentlyDone({ state: 'DONE', updated_at: '2026-11-20T12:00:00Z' }, now)).toBe(false);
  });
});

describe('new task form (spec 11 §4)', () => {
  it('requires a title and an assignee and refuses a past due date', () => {
    const { errors, input } = validateNewTask({ ...emptyTaskValues(null), title: 'ab', dueOn: '2026-12-01' }, TODAY);
    expect(input).toBeNull();
    expect(errors).toMatchObject({ title: 'title_short', assignee: 'required', dueOn: 'past' });
  });

  it('builds the contract body with a weekly repeat and a Saudi due time', () => {
    const values = {
      ...emptyTaskValues(ME),
      title: 'تقرير أسبوعي',
      dueOn: '2026-12-14',
      dueTime: '09:30',
      checklist: [' جمع الأرقام '],
      checklistCloses: true,
      repeat: { frequency: 'WEEKLY' as const, intervalDays: '', weekdays: [4, 1], monthDay: '', ends: 'AFTER_COUNT' as const, endsAfter: '10', endsOn: '' },
    };
    const { input } = validateNewTask(values, TODAY);
    expect(input).toMatchObject({
      title: 'تقرير أسبوعي',
      assignee_membership_id: ME,
      pool_role_id: null,
      due_on: '2026-12-14',
      due_at: '2026-12-14T06:30:00Z',
      checklist: ['جمع الأرقام'],
      checklist_closes: true,
      close_on_record: false,
      repeat: { frequency: 'WEEKLY', weekdays: [1, 4], ends: 'AFTER_COUNT', ends_after: 10 },
    });
  });

  it('needs a due date for a repeat and checks its parts', () => {
    const repeat = { frequency: 'MONTHLY' as const, intervalDays: '', weekdays: [], monthDay: '40', ends: 'NEVER' as const, endsAfter: '', endsOn: '' };
    expect(validateNewTask({ ...emptyTaskValues(ME), title: 'شهري', repeat }, TODAY).errors.dueOn).toBe('required_for_repeat');
    expect(validateNewTask({ ...emptyTaskValues(ME), title: 'شهري', dueOn: TODAY, repeat }, TODAY).errors.monthDay).toBe('month_day');
  });

  it('record proof wins over checklist proof', () => {
    const { input } = validateNewTask(
      {
        ...emptyTaskValues(ME),
        title: 'متابعة سلفة',
        record: { type: 'LOAN', id: '7b000000-0000-4000-8000-000000000001' },
        closeOnRecord: true,
        checklist: ['أ'],
        checklistCloses: true,
      },
      TODAY,
    );
    expect(input).toMatchObject({ close_on_record: true, checklist_closes: false });
  });

  it('converts Saudi wall time to UTC', () => {
    expect(saudiInstant('2026-12-14', '02:00')).toBe('2026-12-13T23:00:00Z');
  });
});

describe('reasons, comments, reminders', () => {
  it('checks reason lengths per action', () => {
    expect(reasonError('wait', ' ')).toBe('required');
    expect(reasonError('close-unproven', 'قصير')).toBe('reason_short');
    expect(reasonError('close-unproven', 'لم يصل إثبات الصرف من البنك')).toBeUndefined();
    expect(reasonError('wait', 'x'.repeat(301))).toBe('reason_long');
  });

  it('finds the mention being typed and keeps only mentions still in the text', () => {
    expect(mentionQuery('مرحبا @فه', 9)).toEqual({ start: 6, query: 'فه' });
    expect(mentionQuery('email@x', 7)).toBeNull();
    const chosen = [
      { membershipId: 'a', label: 'فهد · EMP-0001' },
      { membershipId: 'b', label: 'نورة · EMP-0002' },
    ];
    expect(mentionsInText('شكرًا @فهد · EMP-0001', chosen)).toEqual(['a']);
  });

  it('allows editing a comment for 15 minutes', () => {
    const now = Date.parse('2026-12-13T10:00:00Z');
    expect(mayEditComment('2026-12-13T09:50:00Z', now)).toBe(true);
    expect(mayEditComment('2026-12-13T09:40:00Z', now)).toBe(false);
  });

  it('blocks a reminder within 24 hours', () => {
    const now = Date.parse('2026-12-13T10:00:00Z');
    expect(reminderBlockedHours('2026-12-13T07:00:00Z', now)).toBe(3);
    expect(reminderBlockedHours('2026-12-12T09:00:00Z', now)).toBeNull();
  });
});

describe('small helpers', () => {
  it('links records to their pages', () => {
    expect(recordHref({ type: 'LOAN', id: 'x' })).toBe('/loans/x');
    expect(recordHref({ type: 'IDENTITY_DOCUMENT', id: 'd' }, 'e')).toBe('/people/employees/e?tab=documents');
    expect(recordHref({ type: 'IDENTITY_DOCUMENT', id: 'd' })).toBeNull();
  });
  it('caps the badge and reads title keys', () => {
    expect(formatBadge(7)).toBe('7');
    expect(formatBadge(140)).toBe('99+');
    expect(titleKeyOf('tasks.auto.loan_disburse')).toBe('auto.loan_disburse');
    expect(titleKeyOf('bad key!')).toBeNull();
  });
});
