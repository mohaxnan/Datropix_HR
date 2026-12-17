import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeCustodyTab } from './EmployeeCustody';
import { CustodyRequestsPage } from './RequestsPage';
import { proposedReturn, refusalOf, stageOf } from './custodyModel';
import type { Assignment } from './custodyTypes';

// HR's side of the lifecycle (T-0154 W2a): requests, transfer, answering an objection, the papers.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([
  PERMISSION.employeeRead,
  PERMISSION.custodyAssetRead,
  PERMISSION.custodyAssetManage,
  PERMISSION.custodyAssignmentRead,
  PERMISSION.custodyAssignmentManage,
]);
const CAR = 'سيارة خدمة';
const today = todayCivilDate();

/** The signed-in officer is employee 6; the items are with employees 1 and 2. */
function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createCustodyDb({ people, withRequests: true });
  db.meEmployeeId = people.employees[5]!.id;
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.meEmployeeId }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createCustodyHandlers(db)]);
  const [first, second, third] = people.employees as [(typeof people.employees)[0], (typeof people.employees)[0], (typeof people.employees)[0]];
  return {
    db,
    client,
    people,
    first,
    second,
    third,
    laptop: db.assignments[0]!,
    car: db.assignments[2]!,
    tab: (employeeId: string, locale: 'ar' | 'en' = 'en') => renderScreen(<EmployeeCustodyTab employeeId={employeeId} />, { client, permissions: HR, locale }),
    requests: (locale: 'ar' | 'en' = 'en', permissions = HR) => renderScreen(<CustodyRequestsPage />, { client, permissions, locale }),
  };
}
const objected = (item: Assignment) => {
  item.dispute = { reason: 'MISSING_ACCESSORIES', note: 'No charger', disputed_at: '2026-12-02T07:00:00Z', resolved_at: null };
};
const button = (name: RegExp) => screen.findByRole('button', { name });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('requests', () => {
  it('an approved one is handed over from its row, with an asset of the type, and is closed by it', async () => {
    const api = setup();
    const { user } = api.requests();
    const row = (await screen.findByRole('link', { name: api.third.full_name_en! })).closest('tr')!;
    expect(row).toHaveTextContent('Request: Laptop');
    expect(screen.getByRole('button', { name: 'To hand over (1)' })).toHaveAttribute('aria-pressed', 'true');
    await user.click(within(row).getByRole('button', { name: 'Hand over' }));
    const dialog = await screen.findByRole('dialog', { name: `Hand over custody to ${api.third.full_name_en}` });
    const asset = await within(dialog).findByLabelText(/^Asset/);
    await waitFor(() => expect(within(asset).getAllByRole('option')).toHaveLength(2));
    await user.selectOptions(asset, within(asset).getByRole('option', { name: /IT-0003/ }));
    // The usual accessories of the type are proposed; the bag was not handed over, a mouse was.
    await user.click(await within(dialog).findByRole('checkbox', { name: 'حقيبة' }));
    await user.type(within(dialog).getByLabelText('Another accessory'), 'Mouse{Enter}');
    await user.click(within(dialog).getByRole('button', { name: 'Hand over' }));
    expect(await screen.findByText(/was handed to/)).toBeVisible();
    expect(api.db.assignments.at(-1)).toMatchObject({ employee_id: api.third.id, accessories: ['شاحن', 'Mouse'], request_id: api.db.requests[0]!.id });
    expect(api.db.requests[0]!.status).toBe('COMPLETED');
    expect(await screen.findByText('No request waits for a hand-over')).toBeVisible();
  });

  it('HR closes one with a reason, and both read it on the request', async () => {
    const api = setup();
    const { user } = api.requests();
    await user.click(await button(/^Close the request/));
    const dialog = await screen.findByRole('dialog', { name: 'Close the request without acting on it?' });
    expect(within(dialog).getByText(/the employee is notified/)).toBeVisible();
    await user.type(within(dialog).getByLabelText('Reason'), 'No laptop before January');
    await user.click(within(dialog).getByRole('button', { name: 'Yes, close it' }));
    await waitFor(() => expect(api.db.requests[0]).toMatchObject({ status: 'CANCELLED', close_reason: 'No laptop before January' }));
    await user.click(await button(/^All requests/));
    expect(await screen.findByText('No laptop before January')).toBeVisible();
  });

  it('a damaged item collected from a request: the next step is offered, not taken', async () => {
    const api = setup();
    const view = renderScreen(<CustodyRequestsPage />, { client: api.client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssignmentRead, PERMISSION.custodyAssignmentManage, PERMISSION.custodyDamageManage]), locale: 'en' });
    await view.user.click(await button(/^To collect/));
    await view.user.click(await button(/^Collect$/));
    const dialog = await screen.findByRole('dialog');
    await view.user.selectOptions(within(dialog).getByLabelText(/Condition at return/), 'DAMAGED');
    await view.user.click(within(dialog).getByRole('button', { name: 'Record the return' }));
    expect(await screen.findByText(/Nothing was asked of the employee/)).toBeVisible();
    expect(api.db.damage.cases).toHaveLength(0);
    await view.user.click(await button(/^Open a damage or loss case/));
    expect(await screen.findByRole('dialog', { name: `Damage or loss case: ${CAR}` })).toBeVisible();
  });

  it('withdrawn meanwhile: nothing is handed over, and the words say why', async () => {
    const api = setup();
    const { user } = api.requests();
    await user.click(await button(/^Hand over$/));
    const dialog = await screen.findByRole('dialog');
    const asset = await within(dialog).findByLabelText(/^Asset/);
    await waitFor(() => expect(within(asset).getAllByRole('option')).toHaveLength(2));
    await user.selectOptions(asset, within(asset).getByRole('option', { name: /IT-0003/ }));
    api.db.requests[0]!.status = 'CANCELLED';
    await user.click(within(dialog).getByRole('button', { name: 'Hand over' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/no longer waits for a hand-over, so nothing was handed over/);
    expect(within(dialog).queryByRole('button', { name: 'Hand over' })).toBeNull();
    expect(api.db.assignments).toHaveLength(3);
  });

  it('an item to collect is returned from its row; a missing accessory is named', async () => {
    const api = setup();
    const { user } = api.requests();
    await user.click(await button(/^To collect/));
    await user.click(await button(/^Collect$/));
    const dialog = await screen.findByRole('dialog', { name: `Return ${CAR}` });
    await user.selectOptions(within(dialog).getByLabelText(/^Condition/), 'DAMAGED');
    expect(within(dialog).getByRole('note')).toHaveTextContent(/goes to maintenance/);
    await user.click(within(dialog).getByRole('checkbox', { name: 'مفتاح احتياطي' }));
    await user.click(within(dialog).getByRole('button', { name: /^Record/ }));
    expect(await screen.findByText(/recorded as damaged; it is in maintenance now/)).toBeVisible();
    expect(api.car).toMatchObject({ status: 'RETURNED', condition_in: 'DAMAGED', accessories_missing: ['مفتاح احتياطي'] });
    expect(api.db.assets.find((asset) => asset.asset_code === 'CAR-01')!.state).toBe('MAINTENANCE');
    expect(api.db.requests[1]!.status).toBe('COMPLETED');
  });

  it('every status stands in "All requests"; a reader gets no buttons', async () => {
    const api = setup();
    api.db.requests[0]!.status = 'REJECTED';
    const { user } = api.requests('ar', grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssignmentRead]));
    await user.click(await button(/^كل الطلبات/));
    const table = await screen.findByRole('table', { name: 'طلبات العهد' });
    await waitFor(() => expect(within(table).getAllByRole('row')).toHaveLength(1 + 3));
    expect(within(table).getByText('مرفوض')).toBeVisible();
    expect(within(table).getByText('بانتظار الاستلام')).toBeVisible();
    expect(within(table).queryByRole('button')).toBeNull();
  });
});

describe('an employee objects', () => {
  it('HR reads why, corrects the hand-over, and he is asked again', async () => {
    const api = setup();
    objected(api.laptop);
    const { user } = api.tab(api.first.id);
    expect(await screen.findByText('No charger')).toBeVisible();
    // A disputed hand-over is settled first: no return, no transfer, no receipt.
    const row = screen.getByText('No charger').closest('tr')!;
    expect(within(row).getAllByRole('button').map((one) => one.textContent)).toEqual(['Correct the hand-over', 'Cancel the hand-over']);
    await user.click(within(row).getByRole('button', { name: 'Correct the hand-over' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('checkbox', { name: 'شاحن' }));
    await user.selectOptions(within(dialog).getByLabelText(/^Condition/), 'GOOD');
    await user.click(within(dialog).getByRole('button', { name: 'Save and ask again' }));
    expect(await screen.findByText(/was corrected, and the employee is asked to confirm again/)).toBeVisible();
    expect(api.laptop).toMatchObject({ condition_out: 'GOOD', accessories: ['حقيبة'] });
    expect(await screen.findByText('Receipt not confirmed')).toBeVisible();
  });

  it('or cancels it: the asset is available again', async () => {
    const api = setup();
    objected(api.laptop);
    const { user } = api.tab(api.first.id);
    await user.click(await button(/^Cancel the hand-over/));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, cancel the hand-over' }));
    expect(await screen.findByText(/was cancelled; it is available again/)).toBeVisible();
    expect(api.laptop.status).toBe('CANCELLED');
    expect(api.db.assets[0]!.state).toBe('AVAILABLE');
  });
});

describe('transfer', () => {
  it('ends one custody and starts the next; a damaged item is not offered', async () => {
    const api = setup();
    const { user } = api.tab(api.second.id);
    await user.click(await button(/^Transfer$/));
    const dialog = await screen.findByRole('dialog', { name: `Transfer ${CAR} to another employee` });
    const condition = within(dialog).getByLabelText(/^Condition now/);
    expect(within(condition).queryByRole('option', { name: 'Damaged' })).toBeNull();
    const to = within(dialog).getByLabelText(/^To the employee/);
    await waitFor(() => expect(within(to).getAllByRole('option').length).toBeGreaterThan(3));
    expect(within(to).queryByRole('option', { name: new RegExp(api.second.employee_code) })).toBeNull();
    await user.selectOptions(to, api.third.id);
    await user.selectOptions(condition, 'GOOD');
    await user.click(within(dialog).getByRole('button', { name: 'Transfer' }));
    expect(await screen.findByText(/who is asked to confirm the receipt/)).toBeVisible();
    expect(api.car).toMatchObject({ status: 'RETURNED', returned_on: today });
    expect(api.db.assignments.at(-1)).toMatchObject({ employee_id: api.third.id, status: 'OPEN', acknowledged: false, accessories: ['مفتاح احتياطي'] });
  });
});

describe('his own custody', () => {
  it('offers no step and says that somebody else does it', async () => {
    const api = setup();
    api.db.meEmployeeId = api.second.id;
    api.tab(api.second.id);
    expect(await screen.findByText(/This is your own custody: someone else who may manage custody/)).toBeVisible();
    expect(screen.queryByRole('button', { name: /^(Return|Transfer|Hand over custody)/ })).toBeNull();
  });

  it('he is not offered as the receiver, and his own approved request is handed over by somebody else', async () => {
    const api = setup();
    api.db.meEmployeeId = api.third.id;
    const page = api.requests();
    expect(await screen.findByText(/^This is your own custody/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Hand over' })).toBeNull();
    page.unmount();
    const { user } = api.tab(api.second.id);
    await user.click(await button(/^Transfer$/));
    const to = within(await screen.findByRole('dialog')).getByLabelText(/^To the employee/);
    await waitFor(() => expect(within(to).getAllByRole('option').length).toBeGreaterThan(3));
    await waitFor(() => expect(within(to).queryByRole('option', { name: new RegExp(api.third.employee_code) })).toBeNull());
  });

  it('and when only the server knows it, its refusal says the same', async () => {
    const own = http.post('*/v1/custody/assignments/:id/return', () =>
      HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'employee_id', code: 'OWN_CUSTODY' }] } }, { status: 400 }),
    );
    const api = setup([own]);
    const { user } = api.tab(api.second.id, 'ar');
    await user.click(await button(/^إرجاع$/));
    const dialog = await screen.findByRole('dialog');
    await user.selectOptions(within(dialog).getByLabelText(/الحالة عند الإرجاع/), 'GOOD');
    await user.click(within(dialog).getByRole('button', { name: 'سجّل الإرجاع' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/لا يمكنك تنفيذ هذا على عهدتك أنت.*يجب أن ينفذه شخص آخر/);
  });
});

describe('papers', () => {
  it('the clearance is offered to who holds nothing, the receipts by what happened', async () => {
    const saved: string[] = [];
    Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      if (this.download) saved.push(this.download);
    });
    const api = setup();
    Object.assign(api.car, { status: 'RETURNED', returned_on: today, condition_in: 'GOOD' });
    const { user } = api.tab(api.second.id);
    await user.click(await button(/^Custody clearance/));
    await user.click(await button(/^Hand-over receipt/));
    await user.click(await button(/^Return receipt/));
    await waitFor(() => expect(saved).toEqual(['custody-clearance.pdf', 'custody-handover-CAR-01.pdf', 'custody-return-CAR-01.pdf']));
    click.mockRestore();
  });

  it('a lost item has no return receipt, and who still holds something no clearance', async () => {
    const api = setup();
    Object.assign(api.laptop, { status: 'RETURNED', returned_on: today, condition_in: 'LOST' });
    api.tab(api.first.id);
    // The stage, and the condition it came back in.
    expect(await screen.findAllByText('Lost')).toHaveLength(2);
    expect(screen.queryByRole('button', { name: /^(Return receipt|Custody clearance)/ })).toBeNull();
  });
});

describe('rules', () => {
  it('the stage of a server that does not send it', () => {
    const base = { status: 'OPEN', acknowledged: false } as Assignment;
    expect(stageOf(base)).toBe('AWAITING_RECEIPT');
    expect(stageOf({ ...base, acknowledged: true })).toBe('HELD');
    expect(stageOf({ ...base, status: 'RETURNED' })).toBe('RETURNED');
    expect(stageOf({ ...base, stage: 'DISPUTED' })).toBe('DISPUTED');
  });

  it.each([
    ['2026-12-16', 12, '2027-12-16'],
    ['2026-08-31', 6, '2027-02-28'],
    ['2026-12-16', null, ''],
    ['', 3, ''],
  ])('%s + %s months = %s', (from, months, expected) => {
    expect(proposedReturn(from, months)).toBe(expected);
  });

  it('a refusal of the whole step is told apart from a wrong field', () => {
    expect(refusalOf([{ field: 'status', code: 'NOT_OPEN' }])).toBe('closed');
    expect(refusalOf([{ field: 'returned_on', code: 'IN_THE_FUTURE' }])).toBeNull();
  });
});
