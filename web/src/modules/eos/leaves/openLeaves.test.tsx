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
  return { id, leave_request_id: id, start_date: '2026-03-10', end_date: '2026-03-14', days_x100: 500, held_x100: 0, decided: false, ...patch };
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
        http.post(SUBMIT, async ({ request }) => void sent.push(await request.clone().json())),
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
const SENT = 'The settlement was sent for approval.';

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('leaves that are still open in a settlement (T-0153)', () => {
  it('one that holds no balance is named, and the settlement goes on only with its id', async () => {
    const one = leave(1);
    const w = world([one]);
    const { user } = w.show();
    expect(await screen.findByText(/^This employee has a leave, or a change of an approved leave, that is not final yet/)).toBeInTheDocument();
    expect(screen.getByText('The annual leave balance in this settlement is not lower because of it.')).toBeInTheDocument();
    expect(screen.getByText(/^The settlement can be sent before it is decided/)).toBeInTheDocument();
    const dialog = await ask(user);
    expect(dialog.getByText(/^Leave request:/)).toHaveTextContent('2026');
    expect(dialog.getByText('Days: 5')).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Yes, send for approval' })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Send with these open' }));
    expect(await screen.findByText(SENT)).toBeInTheDocument();
    expect(w.sent).toEqual([{ seen_open_leaves: [one.id] }]);
    expect(await screen.findByText('The settlement was sent, so it can only be refused now.')).toBeInTheDocument();
  });

  it('one that makes the paid balance lower has to be decided first: said before the click, with the link, and no way on', async () => {
    const w = world([leave(1, { held_x100: 450, approval_request_id: REQUEST })]);
    const { user } = w.show({ permissions: [...HR, P.approvalsRead] });
    expect(await screen.findByText(/balance of this settlement now: 4\.5\. They are neither taken nor lost/)).toBeInTheDocument();
    expect(screen.getByText(/^The settlement is not sent before whatever makes the leave balance lower here is decided/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /^Open the request/ })).toHaveAttribute('href', `/requests/${REQUEST}`);
    const dialog = await ask(user);
    expect(dialog.getByRole('link', { name: /^Open the request/ })).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: /send/i })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Close' }));
    // Decided meanwhile: the page looks before it says no again.
    w.set([]);
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    expect(await screen.findByText(/had an open leave, and it is not open any more\. Recalculate/)).toBeInTheDocument();
    expect(w.sent).toEqual([]);
  });

  it('who may not read requests gets no link; a change says what it does to the days', async () => {
    world([leave(1, { change: 'EARLY_RETURN', days_x100: -200, approval_request_id: REQUEST }), leave(2, { change: 'EXTEND', days_x100: 100, held_x100: 100 })]).show();
    expect(await screen.findByText(/^Request to return early from an approved leave:/)).toBeInTheDocument();
    expect(screen.getByText('Days it takes off the leave: 2')).toBeInTheDocument();
    expect(screen.getByText('Days it adds: 1')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /^Open the request/ })).toBeNull();
  });

  it('one that came meanwhile: refused, then shown and confirmed by name', async () => {
    const w = world([]);
    const { user } = w.show();
    const first = await ask(user);
    w.set([leave(1)]);
    await user.click(first.getByRole('button', { name: 'Yes, send for approval' }));
    const again = within(await screen.findByRole('dialog'));
    expect(await again.findByText(/a leave is still open that you had not been shown/)).toBeInTheDocument();
    await user.click(again.getByRole('button', { name: 'Send with these open' }));
    expect(await screen.findByText(SENT)).toBeInTheDocument();
    expect(w.sent).toEqual([{ seen_open_leaves: [] }, { seen_open_leaves: [leave(1).id] }]);
  });

  it.each([
    [[leave(1, { decided: true })], /decided a moment ago and is being applied/],
    [[leave(1, { held_x100: 500 })], /its leave balance is lower because of a leave that is still open/],
  ])('the other refusals say what to do and send nothing (%#)', async (now, said) => {
    const w = world([]);
    const { user } = w.show();
    const dialog = await ask(user);
    w.set(now);
    await user.click(dialog.getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText(said)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(w.settlement.status).toBe('DRAFT');
  });

  it('refused and not readable: it says that the leave is not shown', async () => {
    const w = world([]);
    const { user } = w.show();
    const dialog = await ask(user);
    w.set([leave(1)]);
    const original = eosApi.get;
    const broken = vi.spyOn(eosApi, 'get').mockImplementation(() => Promise.reject(new TypeError('network')) as unknown as ReturnType<typeof original>);
    await user.click(dialog.getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText(/has an open leave, and it could not be read/)).toBeInTheDocument();
    broken.mockRestore();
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

  it('is said in Arabic too', async () => {
    world([leave(1, { held_x100: 500 })]).show({ locale: 'ar' });
    expect(await screen.findByText(/^لا تُرسل المخالصة قبل أن يُحسم/)).toBeInTheDocument();
    expect(screen.getByText(/ليست الآن في رصيد هذه المخالصة: 5\. لم تُؤخذ إجازةً ولم تضع/)).toBeInTheDocument();
  });
});
