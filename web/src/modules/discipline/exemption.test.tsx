import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createDisciplineDb, createDisciplineHandlers, decideObjection, decideViolation, exemptMock, fileObjection, record, toMyViolation } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { exemptReasonError, exemptRefusal } from './exemptModel';
import { exemptedMoney } from './caseModel';
import { ViolationPage } from './ViolationsPages';

vi.setConfig({ testTimeout: 25_000 });

const ADMIN = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineExempt, PERMISSION.payrollRunRead]);
const REASON = 'The medical report was accepted after the decision.';

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people });
  const sent: unknown[] = [];
  const watch = http.post('*/v1/discipline/violations/:id/exemption', async ({ request }) => {
    sent.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([watch, ...extra, ...createPeopleHandlers(people), ...createDisciplineHandlers(db)]);
  // Approved, 600.00 taken, no objection any more.
  const taken = db.violations[2]!;
  decideObjection(db, db.objections[0]!, { outcome: 'REJECTED', reason: 'The absence is proven.', amended_amount: null });
  return { client, db, sent, taken };
}

const open = async (user: ReturnType<typeof renderScreen>['user']) => {
  await user.click(await screen.findByRole('button', { name: 'Exempt from the penalty' }));
  return screen.findByRole('dialog', { name: /^Exempt / });
};

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('exempting from a penalty', () => {
  it('asks what happens to money that was taken, chooses nothing itself, and pays it back when told so', async () => {
    const { client, db, sent, taken } = mockApi();
    const { user } = renderScreen(<ViolationPage id={taken.id} />, { client, permissions: ADMIN, locale: 'en' });
    const dialog = await open(user);
    expect(within(dialog).getByRole('group', { name: /SAR 600\.00 was deducted/ })).toBeInTheDocument();
    for (const radio of within(dialog).getAllByRole('radio')) expect(radio).not.toBeChecked();
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    expect(within(dialog).getByText('Choose what happens to the deducted amount.')).toBeInTheDocument();
    expect(sent).toEqual([]);

    await user.click(within(dialog).getByRole('radio', { name: /Pay it back/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    expect(await screen.findByText('The employee was exempted from the penalty.')).toBeInTheDocument();
    expect(sent).toEqual([{ reason: REASON, taken_money: 'REFUND' }]);
    const section = await screen.findByRole('region', { name: 'Exemption' });
    expect(within(section).getByText('To be paid back in a coming payroll')).toBeInTheDocument();
    expect(within(section).getByText(REASON)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Exempt from the penalty' })).toBeNull();
    // He sees that he was exempted and what comes back, not why.
    expect(toMyViolation(db, taken)).toMatchObject({ refund_due: 60_000, exempted_at: expect.any(String) as string });
    expect(JSON.stringify(toMyViolation(db, taken))).not.toContain(REASON);
  });

  it('says that the money stays taken when it is kept', async () => {
    const { client, taken } = mockApi();
    const { user } = renderScreen(<ViolationPage id={taken.id} />, { client, permissions: ADMIN, locale: 'en' });
    const dialog = await open(user);
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('radio', { name: /It stays deducted/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    expect(await screen.findByText('SAR 600.00 was deducted before the exemption and stays deducted')).toBeInTheDocument();
  });

  it('asks nothing about money that was not taken, and points at the payroll to calculate again', async () => {
    const { client, db, sent } = mockApi();
    const pending = db.violations[1]!;
    decideViolation(db, pending.id, true);
    Object.assign(pending, { deduction_status: 'IN_PAYROLL', payroll_run_id: '90000000-0000-4000-8000-000000000017' });
    const { user } = renderScreen(<ViolationPage id={pending.id} />, { client, permissions: ADMIN, locale: 'en' });
    const dialog = await open(user);
    expect(within(dialog).queryByRole('radio')).toBeNull();
    expect(within(dialog).getByText(/the payroll has to be calculated again/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    expect(await screen.findByRole('link', { name: 'Open the payroll' })).toHaveAttribute('href', '/payroll/runs/90000000-0000-4000-8000-000000000017');
    expect(sent).toEqual([{ reason: REASON }]);
  });

  it('asks with the new amount when a payroll took the money meanwhile', async () => {
    const { client, db } = mockApi();
    const scheduled = db.violations[1]!;
    decideViolation(db, scheduled.id, true);
    const { user } = renderScreen(<ViolationPage id={scheduled.id} />, { client, permissions: ADMIN, locale: 'en' });
    const dialog = await open(user);
    expect(within(dialog).getByText('Nothing was deducted from the salary yet, and nothing will be.')).toBeInTheDocument();
    Object.assign(scheduled, { deduction_status: 'DEDUCTED', deducted_amount: 1_500 });
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    expect(await within(dialog).findByText(/The deducted amount changed/)).toBeInTheDocument();
    expect(within(dialog).getByRole('group', { name: /SAR 15\.00 was deducted/ })).toBeInTheDocument();
    expect(within(dialog).queryByText(/Nothing was deducted/)).toBeNull();
    expect(db.exemptions.size).toBe(0);
  });

  it('is offered only where the server allows it', async () => {
    const { client, db, taken } = mockApi();
    db.mayExempt = false;
    const { unmount } = renderScreen(<ViolationPage id={taken.id} />, { client, permissions: ADMIN, locale: 'en' });
    await screen.findByText('1 of 3');
    expect(screen.queryByRole('button', { name: 'Exempt from the penalty' })).toBeNull();
    unmount();
    db.mayExempt = true;
    // Not decided yet: nothing to be exempted from.
    renderScreen(<ViolationPage id={db.violations[1]!.id} />, { client, permissions: ADMIN, locale: 'en' });
    await screen.findByText('2 of 3');
    expect(screen.queryByRole('button', { name: 'Exempt from the penalty' })).toBeNull();
  });

  it('says what to do first when the payroll was sent for approval', async () => {
    const { client, taken } = mockApi([
      http.post('*/v1/discipline/violations/:id/exemption', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'item', code: 'IN_RUN' }] } }, { status: 409 }),
      ),
    ]);
    const { user } = renderScreen(<ViolationPage id={taken.id} />, { client, permissions: ADMIN, locale: 'en' });
    const dialog = await open(user);
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('radio', { name: /It stays deducted/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Exempt' }));
    await waitFor(() => expect(within(dialog).getByRole('alert')).toHaveTextContent(/Take that payroll back first/));
  });

  it('checks the length of the reason and knows every refusal', () => {
    expect(exemptReasonError('  ')).toBe('form.required');
    expect(exemptReasonError('123456789')).toBe('exempt.err.reason');
    expect(exemptReasonError('1234567890')).toBeNull();
    const failure = (field: string, code: string) => ({ kind: 'error', code: 'CONFLICT', details: [{ field, code }] }) as unknown as Parameters<typeof exemptRefusal>[0];
    expect(exemptRefusal(failure('status', 'ALREADY_EXEMPTED'))).toEqual({ key: 'exempt.err.already', final: true });
    expect(exemptRefusal(failure('item', 'PAYROLL_BUSY'))).toEqual({ key: 'exempt.err.busy', final: false });
    expect(exemptRefusal(failure('x', 'OTHER'))).toBeNull();
  });
});

describe('after the exemption', () => {
  const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord, PERMISSION.disciplineExempt, PERMISSION.disciplineObjectionDecide]);
  function plain(extra: RequestHandler[] = []) {
    const people = createPeopleDb({ count: 8 });
    const db = createDisciplineDb({ people });
    const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createDisciplineHandlers(db)]);
    return { client, db };
  }
  /** Approved, 600.00 taken, exempted with the money kept, and the deadline to object is open. */
  function kept(db: ReturnType<typeof plain>['db']) {
    const one = record(db, { employee_id: db.people.employees[5]!.id, violation_code: 'absence_one_day', occurred_on: db.today, investigation_notes: 'Absent.' });
    decideViolation(db, one.id, true);
    Object.assign(one, { deduction_status: 'DEDUCTED', deducted_amount: one.deduction_amount });
    exemptMock(db, one, { reason: REASON, taken_money: 'KEEP' });
    return one;
  }

  it('a dismissal that fell no longer asks to end the employment, on paper neither', async () => {
    const { client, db } = plain();
    const one = record(db, { employee_id: db.people.employees[5]!.id, violation_code: 'assault_at_work', occurred_on: db.today, investigation_notes: 'A fight.' });
    decideViolation(db, one.id, true);
    const first = renderScreen(<ViolationPage id={one.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByText(/^The dismissal was approved/)).toBeInTheDocument();
    expect(screen.getByText('The penalty is dismissal: ending the contract and the end-of-service settlement are a separate step.')).toBeInTheDocument();
    first.unmount();
    exemptMock(db, one, { reason: REASON });
    renderScreen(<ViolationPage id={one.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByRole('region', { name: 'Exemption' })).toBeInTheDocument();
    expect(screen.queryByText(/^The dismissal was approved/)).toBeNull();
    expect(screen.queryByText('The penalty is dismissal: ending the contract and the end-of-service settlement are a separate step.')).toBeNull();
    expect(screen.getByText('Notice of an exemption from a penalty')).toBeInTheDocument();
    expect(screen.queryByText('Notice of a penalty decision')).toBeNull();
    expect(screen.queryByText(/^You may object in writing/)).toBeNull();
  });

  it('kept money can still be objected to: the deadline shows, HR answers, and the money comes back', async () => {
    const { client, db } = plain();
    const one = kept(db);
    const first = renderScreen(<ViolationPage id={one.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByText(/^Last day to object/)).toBeInTheDocument();
    first.unmount();
    const objection = fileObjection(db, one.id, 'Please look again.');
    const second = renderScreen(<ViolationPage id={one.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByText(/^Answer the objection by/)).toBeInTheDocument();
    await second.user.click(screen.getByRole('button', { name: 'Actions' }));
    expect(await screen.findByRole('menuitem', { name: 'Answer objection' })).toBeInTheDocument();
    second.unmount();
    decideObjection(db, objection, { outcome: 'ACCEPTED', reason: 'He was ill.', amended_amount: null });
    renderScreen(<ViolationPage id={one.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByText('SAR 600.00 to refund')).toBeInTheDocument();
    expect(screen.queryByText(/was deducted before the exemption and stays deducted/)).toBeNull();
  });

  it('counts what each of the two gave back, once', () => {
    const exemption = { refund_due: 0, refunded_amount: 0, taken_money: 'KEEP' as const, taken_amount: 600, exempted_at: '2026-12-10T08:00:00Z' };
    const objection = { refund_due: 0, refunded_amount: 200, decided_at: '2026-12-20T08:00:00Z' };
    expect(exemptedMoney(exemption)).toEqual({ key: 'exempted_kept', amount: 600 });
    expect(exemptedMoney(exemption, { ...objection, refund_due: 200, refunded_amount: 0 })).toEqual({ key: 'refund', amount: 200 });
    expect(exemptedMoney(exemption, objection)).toEqual({ key: 'exempted_kept', amount: 400 });
    expect(exemptedMoney(exemption, { ...objection, refunded_amount: 600 })).toEqual({ key: 'exempted_refunded', amount: 600 });
    // Given back before the exemption: it is not in what was taken any more.
    expect(exemptedMoney(exemption, { ...objection, decided_at: '2026-12-01T08:00:00Z' })).toEqual({ key: 'exempted_kept', amount: 600 });
  });

  it('is said also when the log cannot be read, and nothing is said of the money then', async () => {
    const { client, db } = plain([http.get('*/v1/discipline/log/:id', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }))]);
    renderScreen(<ViolationPage id={kept(db).id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeInTheDocument();
    expect(screen.getAllByText('Exempted from the penalty').length).toBeGreaterThan(0);
    expect(screen.queryByText(/objection period open/)).toBeNull();
    expect(screen.queryByText('Nothing will be deducted')).toBeNull();
    expect(screen.queryByText(/HR and the decision maker only/)).toBeNull();
    // No paper that leaves out the last day to object (q1184-11).
    expect(screen.queryByText('Notice of an exemption from a penalty')).toBeNull();
  });
});
