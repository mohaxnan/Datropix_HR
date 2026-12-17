import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { MyCustodyPage } from './MyCustodyPage';

// The employee's side of custody (T-0154 W2a): confirm or object, ask for an item, ask to give one back.
vi.setConfig({ testTimeout: 30_000 });

const EMPLOYEE = grantedPermissions([PERMISSION.custodyAssignmentRead, PERMISSION.custodyRequestSubmit]);
const LAPTOP = 'حاسب محمول 14 بوصة';
const PHONE = 'جوال عمل';
const today = todayCivilDate();

function setup(extra: RequestHandler[] = [], { linked = true } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createCustodyDb({ people });
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: linked ? db.meEmployeeId : null }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createCustodyHandlers(db)]);
  const open = (locale: 'ar' | 'en' = 'en', permissions = EMPLOYEE) => renderScreen(<MyCustodyPage />, { client, permissions, locale });
  return { db, open, laptop: db.assignments[0]!, phone: db.assignments[1]! };
}
type Api = ReturnType<typeof setup>;

const region = (name: RegExp) => screen.findByRole('region', { name });
async function openReceipt(api: Api) {
  const view = api.open();
  await view.user.click(await screen.findByRole('button', { name: `Check and confirm receipt ${LAPTOP}` }));
  return { ...view, dialog: await screen.findByRole('dialog', { name: 'Confirm receipt of custody' }) };
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('confirming a receipt', () => {
  it('shows what was handed over and the undertaking; without the tick nothing is sent', async () => {
    const api = setup();
    const { user, dialog } = await openReceipt(api);
    expect(within(dialog).getByText('شاحن, حقيبة')).toBeVisible();
    expect(await within(dialog).findByText(/I undertake to look after this item/)).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Confirm receipt' }));
    expect(within(dialog).getByText('Read the undertaking, then tick that you accept it.')).toBeVisible();
    expect(api.laptop.acknowledged).toBe(false);

    await user.click(within(dialog).getByRole('checkbox'));
    await user.click(within(dialog).getByRole('button', { name: 'Confirm receipt' }));
    expect(await screen.findByText(/your receipt of .* was recorded/)).toBeVisible();
    expect(api.laptop).toMatchObject({ acknowledged: true, acknowledged_via: 'EMPLOYEE', undertaking_id: api.db.undertakings[0]!.id });
    expect(within(await region(/^In my custody/)).getByRole('heading', { name: LAPTOP })).toBeVisible();
  });

  it('the text changed meanwhile: nothing is recorded, the new one is read and ticked again', async () => {
    const api = setup();
    const { user, dialog } = await openReceipt(api);
    await user.click(await within(dialog).findByRole('checkbox'));
    api.db.undertakings.push({ ...api.db.undertakings[0]!, id: 'c4000000-0000-4000-8000-000000000002', version: 2, text_en: 'The second wording.' });
    await user.click(within(dialog).getByRole('button', { name: 'Confirm receipt' }));
    expect(await within(dialog).findByText('The second wording.')).toBeVisible();
    expect(within(dialog).getByText(/The company changed the undertaking a moment ago/)).toBeVisible();
    expect(within(dialog).getByRole('checkbox')).not.toBeChecked();
    expect(api.laptop.acknowledged).toBe(false);
    await user.click(within(dialog).getByRole('checkbox'));
    await user.click(within(dialog).getByRole('button', { name: 'Confirm receipt' }));
    await waitFor(() => expect(api.laptop.undertaking_id).toBe('c4000000-0000-4000-8000-000000000002'));
  });

  it('the undertaking cannot be read: there is nothing to confirm', async () => {
    const api = setup([http.get('*/v1/custody/undertaking', () => HttpResponse.json({}, { status: 500 }))]);
    const { dialog } = await openReceipt(api);
    await waitFor(() => expect(within(dialog).queryByText('Undertaking')).toBeVisible());
    expect(await within(dialog).findByRole('button', { name: /again/i })).toBeVisible();
    expect(within(dialog).queryByRole('button', { name: 'Confirm receipt' })).toBeNull();
  });

  it('a type without an undertaking asks for no tick', async () => {
    const api = setup();
    for (const type of api.db.types) type.undertaking_required = false;
    const { user, dialog } = await openReceipt(api);
    expect(within(dialog).queryByRole('checkbox')).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Confirm receipt' }));
    await waitFor(() => expect(api.laptop).toMatchObject({ acknowledged: true, undertaking_id: null }));
  });
});

describe('objecting to a hand-over', () => {
  it('says what is wrong; the receipt is not recorded, and the page shows that it waits for an answer', async () => {
    const api = setup();
    const { user, dialog } = await openReceipt(api);
    await user.click(within(dialog).getByRole('button', { name: 'There is a problem' }));
    const form = await screen.findByRole('dialog', { name: `Problem with the hand-over of ${LAPTOP}` });
    await user.click(within(form).getByRole('button', { name: 'Send' }));
    expect(within(form).getByText('This field is required.')).toBeVisible();
    await user.selectOptions(within(form).getByLabelText(/^What is the problem/), 'OTHER');
    await user.click(within(form).getByRole('button', { name: 'Send' }));
    expect(within(form).getByText('Write what the problem is.')).toBeVisible();
    await user.selectOptions(within(form).getByLabelText(/^What is the problem/), 'MISSING_ACCESSORIES');
    await user.type(within(form).getByLabelText(/^Details/), 'No charger');
    await user.click(within(form).getByRole('button', { name: 'Send' }));

    const waiting = await region(/^Problems waiting for an answer/);
    expect(within(waiting).getByText('No charger')).toBeVisible();
    expect(within(waiting).queryByRole('button')).toBeNull();
    expect(api.laptop).toMatchObject({ acknowledged: false, dispute: { reason: 'MISSING_ACCESSORIES', note: 'No charger' } });
  });
});

describe('asking', () => {
  it('for an item of a type; the request then stands under "My requests"', async () => {
    const api = setup();
    const type = api.db.types.find((candidate) => candidate.category === 'PHONE')!;
    type.return_months = 12;
    const { user } = api.open();
    await user.click(await screen.findByRole('button', { name: 'Request an item' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request an item' });
    await user.click(within(dialog).getByRole('button', { name: 'Send the request' }));
    expect(within(dialog).getByText('This field is required.')).toBeVisible();
    await user.selectOptions(await within(dialog).findByLabelText(/^Type/), type.id);
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Field work');
    await user.click(within(dialog).getByRole('button', { name: 'Send the request' }));
    expect(await screen.findByText('Your request went to your manager.')).toBeVisible();
    expect(api.db.requests[0]).toMatchObject({ kind: 'ISSUE', wanted_on: today, reason: 'Field work', status: 'PENDING' });
    // Proposed from the usual time of the type.
    expect(api.db.requests[0]!.expected_return_on! > addDays(today, 360)).toBe(true);
    expect(within(await region(/^My requests/)).getByText('Waiting for approval')).toBeVisible();
  });

  it('to give an item back, once; then it can be withdrawn', async () => {
    const api = setup();
    const { user } = api.open();
    await user.click(await screen.findByRole('button', { name: `Ask to return it ${PHONE}` }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Send the request' }));
    expect(await screen.findByText('You asked to return it; the custody officer still has to collect it.')).toBeVisible();
    expect(api.db.requests[0]).toMatchObject({ kind: 'RETURN', assignment_id: api.phone.id, status: 'APPROVED' });
    expect(screen.queryByRole('button', { name: /^Ask to return it/ })).toBeNull();

    await user.click(screen.getByRole('button', { name: `Withdraw the request ${PHONE}` }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, withdraw it' }));
    expect(await screen.findByText('The request was withdrawn.')).toBeVisible();
    expect(api.db.requests[0]!.status).toBe('CANCELLED');
    expect(await screen.findByRole('button', { name: `Ask to return it ${PHONE}` })).toBeVisible();
  });

  it('without the right to ask there is no button for it', async () => {
    setup().open('en', grantedPermissions([PERMISSION.custodyAssignmentRead]));
    expect(await screen.findByRole('heading', { name: PHONE })).toBeVisible();
    expect(screen.queryByRole('button', { name: /Request an item|Ask to return/ })).toBeNull();
  });
});

describe('the page', () => {
  it('in Arabic: what waits first, then what I hold with its receipt', async () => {
    const api = setup();
    api.phone.expected_return_on = addDays(today, -2);
    api.open('ar');
    expect(within(await region(/^بانتظار تأكيدك/)).getByRole('button', { name: `راجع وأكّد الاستلام ${LAPTOP}` })).toBeVisible();
    const held = await region(/^في عهدتي/);
    expect(within(held).getByText('تأخرت إعادتها')).toBeVisible();
    expect(within(held).getByRole('button', { name: `إيصال التسليم ${PHONE}` })).toBeVisible();
  });

  it('shows the wording I accepted, also after the company changed it, and why a request was closed', async () => {
    const api = setup();
    api.phone.undertaking_id = api.db.undertakings[0]!.id;
    api.db.undertakings.push({ ...api.db.undertakings[0]!, id: 'new', version: 2, text_en: 'A newer text' });
    api.db.requests.push({
      id: 'r1', employee_id: api.db.meEmployeeId, kind: 'ISSUE', custody_type: null, assignment_id: null, asset_code: null, asset_name: null,
      wanted_on: today, expected_return_on: null, reason: null, status: 'CANCELLED', approval_request_id: null, decided_at: null, created_at: '2026-12-01T07:00:00Z', close_reason: 'None left',
    });
    const { user } = api.open();
    expect(await screen.findByText('None left')).toBeVisible();
    await user.click(await screen.findByRole('button', { name: `Undertaking accepted ${PHONE}` }));
    const dialog = await screen.findByRole('dialog', { name: `Undertaking accepted with ${PHONE}` });
    expect(await within(dialog).findByText(/I undertake to look after this item/)).toBeVisible();
    expect(within(dialog).queryByText('A newer text')).toBeNull();
  });

  it('nothing at all: says when something will appear', async () => {
    const api = setup();
    api.db.assignments.splice(0);
    api.open();
    expect(await screen.findByText('You hold no custody')).toBeVisible();
  });

  it('explains an account without an employee record', async () => {
    setup([], { linked: false }).open('ar');
    expect(await screen.findByText(/حسابك غير مربوط بملف موظف/)).toBeVisible();
  });
});
