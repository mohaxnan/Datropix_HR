import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers, recalculateMockSettlement } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salaryMonth } from '@/mocks/settlementSalaryMock';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import type { Settlement } from '../eosTypes';
import { sheetNotCounted } from './salaryModel';

vi.setConfig({ testTimeout: 20_000 });
const LAST = '2026-03-20';
const SINCE = /^أُكّد حضور الأيام الأخيرة بعد آخر حساب/;
const OLD = /^لم يؤكد أحد حضور هذه الأيام/;

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('a sheet that was confirmed after the settlement was calculated', () => {
  function world(state: 'CONFIRMED' | 'NOT_ASKED') {
    const people = createPeopleDb({ count: 6 });
    const loans = createLoansDb({ people });
    loans.loans.length = 0;
    const db = createEosDb({ loans });
    const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: LAST });
    db.salary.set(settlement.id, [salaryMonth('2026-03', { attendance: 'NOT_REVIEWED', attendance_to: null, amount: 400_000 })]);
    recalculateMockSettlement(db, settlement);
    const day = { days: [], reviewers: [] };
    const request = { id: 'r1', state: 'CONFIRMED', asked_at: '2026-03-21T08:00:00Z', asked_by: null, handed_to: null, decided_at: '2026-03-21T09:00:00Z', decided_by: null, last_day: LAST, day_count: 4, reason: null, days_key: JSON.stringify([LAST, []]) };
    db.sheets.set(settlement.id, { ...day, requests: state === 'CONFIRMED' ? [request] : [] } as never);
    window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
    const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: people.employees[1]!.id, requestable_types: [] }));
    // The calculation takes the days of the sheet: 150.00 for an absence.
    const again = http.post('*/v1/eos/settlements/:id/recalculate', () => {
      db.salary.set(settlement.id, [salaryMonth('2026-03', { attendance: 'SETTLEMENT_SHEET' })]);
      return undefined;
    });
    const view = renderScreen(<EosRoutePage />, { client: createMockApiClient([again, me, ...createPeopleHandlers(people), ...createEosHandlers(db)]), permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage]) });
    return { settlement, ...view };
  }

  it('is said with the way to calculate again, and is over when that was done', async () => {
    const { user } = world('CONFIRMED');
    expect(await screen.findByText(SINCE)).toBeInTheDocument();
    expect(screen.getByText(/^أُكّد حضور هذه الأيام بعد آخر حساب/)).toBeInTheDocument();
    expect(screen.queryByText(OLD)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'أعد الحساب الآن' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /الحساب/ }));
    expect(await screen.findByText(/^الحضور من مراجعة الأيام الأخيرة لهذه المخالصة/)).toBeInTheDocument();
    expect(screen.queryByText(SINCE)).toBeNull();
  });

  it('without a confirmed sheet the old sentence is right and nothing is offered', async () => {
    world('NOT_ASKED');
    expect(await screen.findByText(OLD)).toBeInTheDocument();
    expect(screen.queryByText(SINCE)).toBeNull();
    expect(screen.queryByRole('button', { name: 'أعد الحساب الآن' })).toBeNull();
  });
});

describe('sheetNotCounted', () => {
  const s = (patch: Partial<Settlement>): Settlement =>
    ({ status: 'DRAFT', last_working_day: LAST, attendance_sheet: { state: 'CONFIRMED', changed: false }, salary_months: [salaryMonth('2026-03', { attendance: 'NOT_REVIEWED' })], ...patch }) as Settlement;
  it('holds only for the month of his last day, in a draft, with a sheet that is of today', () => {
    expect(sheetNotCounted(s({}))?.month).toBe('2026-03');
    expect(sheetNotCounted(s({ status: 'PENDING_APPROVAL' }))).toBeNull();
    expect(sheetNotCounted(s({ attendance_sheet: { state: 'CONFIRMED', changed: true } }))).toBeNull();
    expect(sheetNotCounted(s({ attendance_sheet: { state: 'PENDING', changed: false } }))).toBeNull();
    // Dismissed, calculated, asked for again and confirmed (T-0326).
    expect(sheetNotCounted(s({ salary_months: [salaryMonth('2026-03', { attendance: 'LEFT_OUT' as never })] }))?.month).toBe('2026-03');
    // That pay group reads the records: confirming changes no amount.
    expect(sheetNotCounted(s({ salary_months: [salaryMonth('2026-03', { attendance: 'RECORDS' })] }))).toBeNull();
    // An earlier month is not on the sheet of the settlement.
    expect(sheetNotCounted(s({ salary_months: [salaryMonth('2026-02', { attendance: 'NOT_REVIEWED' })] }))).toBeNull();
    expect(sheetNotCounted(s({ salary_months: [salaryMonth('2026-03', { attendance: 'NOT_REVIEWED', decision: 'LEAVE_OUT', counts: false })] }))).toBeNull();
  });
});
