import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers, decideSettlement } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EosSettlementPage } from '../EosSettlementPage';
import { eosApi } from '../eosApi';
import type { OpenLeave } from './openLeavesModel';

vi.setConfig({ testTimeout: 20_000 });
const P = PERMISSION;
const HR = [P.employeeRead, P.eosRead, P.eosManage];
const SUBMIT = '*/v1/eos/settlements/:id/submit';
const REQUEST = 'b9000000-0000-4000-8000-0000000000aa';
const leave = (n: number, patch: Partial<OpenLeave> = {}): OpenLeave => {
  const id = `b9000000-0000-4000-8000-00000000000${n}`;
  return { id, leave_request_id: id, start_date: '2026-03-10', end_date: '2026-03-14', days_x100: 500, held_x100: 0, moves_x100: 0, decided: false, ...patch };
};

function world(leaves: OpenLeave[]) {
  const people = createPeopleDb({ count: 4 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-03-31' });
  db.openLeaves = new Map([[settlement.id, leaves]]);
  const sent: unknown[] = [];
  const extra: RequestHandler[] = [];
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
  const show = ({ permissions = HR as readonly string[], locale = 'en' as 'ar' | 'en' } = {}) =>
    renderScreen(<EosSettlementPage id={settlement.id} />, {
      client: createMockApiClient([
        http.post(SUBMIT, () => void sent.push(1)),
        ...extra,
        http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: people.employees[1]!.id, requestable_types: [] })),
        ...handlers,
      ]),
      permissions: grantedPermissions(permissions as string[]),
      locale,
    });
  const set = (now: OpenLeave[]) => db.openLeaves!.set(settlement.id, now);
  return { db, settlement, sent, extra, show, set, server: createMockApiClient(handlers) };
}
type User = ReturnType<typeof renderScreen>['user'];
const ask = async (user: User) => {
  await user.click(await screen.findByRole('button', { name: 'Send for approval' }));
  return within(await screen.findByRole('dialog'));
};

beforeEach(() => window.history.replaceState(null, '', '/'));

const SEND = { name: 'Send for approval' };
const FIRST = /^These have to be decided or withdrawn first; otherwise the settlement could pay a wrong amount/;

describe('leaves that are still open in a settlement (T-0153)', () => {
  it('named with dates, days and the link; no way to send while it is open', async () => {
    const w = world([leave(1, { approval_request_id: REQUEST })]);
    w.show({ permissions: [...HR, P.approvalsRead] });
    expect(await screen.findByText(/^This employee has a leave, or a change of an approved leave, that is not final yet/)).toBeInTheDocument();
    expect(screen.getByText(FIRST)).toBeInTheDocument();
    expect(screen.getByText(/^Leave request:/)).toHaveTextContent('2026');
    expect(screen.getByText('Days: 5')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /^Open the request/ })).toHaveAttribute('href', `/requests/${REQUEST}`);
    expect(screen.getByRole('button', { name: 'Recalculate' })).toBeInTheDocument();
    expect(screen.queryByRole('button', SEND)).toBeNull();
  });

  it('once it is decided: the balance moved, so the new amount is looked at before anything is sent', async () => {
    const w = world([]);
    w.db.leaveMoved = new Set([w.settlement.id]);
    const { user } = w.show();
    await user.click(await screen.findByRole('button', SEND));
    expect(await screen.findByText(/the leave balance changed since the last calculation\. Recalculate, check the new net amount/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(w.sent).toEqual([]);
  });

  it('who may not read requests gets no link; a change says what it does to the days', async () => {
    world([leave(1, { change: 'EARLY_RETURN', days_x100: -200, approval_request_id: REQUEST }), leave(2, { change: 'EXTEND', days_x100: 100 })]).show();
    expect(await screen.findByText(/^Request to return early from an approved leave:/)).toBeInTheDocument();
    expect(screen.getByText('Days it takes off the leave: 2')).toBeInTheDocument();
    expect(screen.getByText('Days it adds: 1')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /^Open the request/ })).toBeNull();
  });

  it('one that is being applied: to be waited for; with another one that waits, that is decided first', async () => {
    const w = world([leave(1, { decided: true })]);
    const first = w.show();
    expect(await screen.findByText(/^The decision is being applied now, and the settlement is not sent before that is done/)).toBeInTheDocument();
    expect(screen.queryByRole('button', SEND)).toBeNull();
    first.unmount();
    w.set([leave(1, { decided: true }), leave(2)]);
    w.show();
    expect(await screen.findByText(FIRST)).toBeInTheDocument();
    expect(screen.getByText(/^It is decided and is being applied now/)).toBeInTheDocument();
  });

  it.each([
    ['PENDING_APPROVAL', 'The settlement was sent, so these can only be refused now, unless the settlement is returned first. If it is approved while one is open, it goes back to draft and is not confirmed.'],
    ['CONFIRMED', 'The settlement was sent, so these can only be refused now.'],
  ] as const)('of a settlement that is %s it says what can still be done', async (status, said) => {
    const w = world([leave(1)]);
    Object.assign(w.settlement, { status });
    w.show();
    expect(await screen.findByText(said)).toBeInTheDocument();
  });

  it.each([
    [[leave(1, { decided: true })], /decided a moment ago and is being applied/],
    [[leave(1)], /has a leave, or a change of an approved leave, that is not decided yet\. That has to be decided or withdrawn first/],
  ])('one that came meanwhile: refused in words, then shown, and no way to send (%#)', async (now, said) => {
    const w = world([]);
    const { user } = w.show();
    const dialog = await ask(user);
    w.set(now);
    await user.click(dialog.getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText(said)).toBeInTheDocument();
    expect(screen.getByText(/^Leave request:/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('button', SEND)).toBeNull();
    expect(w.settlement.status).toBe('DRAFT');
  });

  it('the balance moved: an approval brings it back to draft, and recalculating ends the warning', async () => {
    const w = world([]);
    await eosApi.submit(w.server, w.settlement.id);
    w.db.leaveMoved = new Set([w.settlement.id]);
    const waiting = w.show();
    expect(await screen.findByText(/annual leave balance.*If it is approved, it goes back to draft/)).toBeInTheDocument();
    waiting.unmount();
    decideSettlement(w.db, w.settlement.id, 'APPROVED');
    expect(w.settlement).toMatchObject({ status: 'DRAFT', warnings: expect.arrayContaining(['LEAVE_BALANCE_CHANGED']) });
    w.show();
    expect(await screen.findByText(/annual leave balance.*Recalculate, check the leave amount/)).toBeInTheDocument();
    await eosApi.recalculate(w.server, w.settlement.id);
    await waitFor(() => expect(w.settlement.warnings).not.toContain('LEAVE_BALANCE_CHANGED'));
  });

  it('approved with one open: back to draft, and the page says what to do', async () => {
    const w = world([]);
    await eosApi.submit(w.server, w.settlement.id);
    w.set([leave(1)]);
    decideSettlement(w.db, w.settlement.id, 'APPROVED');
    expect(w.settlement.status).toBe('DRAFT');
    w.show();
    expect(await screen.findByText(FIRST)).toBeInTheDocument();
  });

  it('is said in Arabic too', async () => {
    world([leave(1)]).show({ locale: 'ar' });
    expect(await screen.findByText(/^يجب أن يُحسم ما يلي أو يُسحب أولًا/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'أرسل للاعتماد' })).toBeNull();
  });
});
