import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createDisciplineDb, createDisciplineHandlers, decideObjection, decideViolation, toMyViolation } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { exemptReasonError, exemptRefusal } from './exemptModel';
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
