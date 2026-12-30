import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, defaultGroupOf, payGroupsOf, placeInGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { GroupSettingsPage } from './GroupSettingsPage';
import { savedMovesOf } from './savedMoves';
import type { GroupPerson } from './useMemberPages';

// A move that is saved already is never replaced without a word (review of #989).
vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const [B, C] = ['المستودع', 'عمال المصنع'];
const arMonth = (month: string) =>
  new Intl.DateTimeFormat('ar-SA-u-ca-gregory-nu-latn', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));
const CONFIRM = 'انقلهم أيضًا، ويحل هذا محل نقلهم المحفوظ.';
const MONTH = /ابتداءً من شهر/;

/** The main group has a run of this month, so people move from `m1` on. */
function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const entity = MOCK_LEGAL_ENTITIES[0]!.id;
  const main = defaultGroupOf(db, entity);
  const b = addPayGroup(db, { legal_entity_id: entity, name_ar: B, name_en: 'Store' });
  const c = addPayGroup(db, { legal_entity_id: entity, name_ar: C, name_en: 'Factory' });
  const [one, two] = people.employees.filter((person) => person.legal_entity_id === entity) as [(typeof people.employees)[number], (typeof people.employees)[number]];
  const now = monthOf(db.today);
  const [m1, m2, m3] = [1, 2, 3].map((n) => shiftMonth(now, n)) as [string, string, string];
  const client = createMockApiClient([...first, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const store = payGroupsOf(db);
  const rowsOf = (id: string) => store.members.filter((row) => row.employee_id === id).map((row) => [row.pay_group_id, row.from_month]);
  return { db, client, main, b, c, one, two, now, m1, m2, m3, store, rowsOf };
}
type Api = ReturnType<typeof setup>;

async function open(api: Api, group: string, locale: 'ar' | 'en' = 'ar') {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(group, 'people'));
  const { user } = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: HR, locale });
  return user;
}
const named = (code: string) => ({ name: new RegExp(code) });

/** The dialog that takes these people out of the group: moved to C, or removed. */
async function leaving(api: Api, group: string, codes: string[], how: 'move' | 'remove') {
  const user = await open(api, group);
  for (const code of codes) await user.click(await screen.findByRole('checkbox', named(code)));
  await user.click(screen.getByRole('button', { name: how === 'move' ? 'نقل الموظف لمسير أخر' : /^إزالة/ }));
  const dialog = within(await screen.findByRole('dialog'));
  if (how === 'move') await user.selectOptions(dialog.getByRole('combobox'), api.c.id);
  return { user, dialog, submit: () => user.click(dialog.getByRole('button', { name: how === 'move' ? 'نقل' : 'إزالة' })) };
}
async function adding(api: Api, codes: string[]) {
  const user = await open(api, api.c.id);
  await user.click(await screen.findByRole('button', { name: 'إضافة موظفين' }));
  const dialog = within(await screen.findByRole('dialog'));
  for (const code of codes) {
    await waitFor(() => expect(dialog.getByRole('checkbox', named(code))).toBeEnabled());
    await user.click(dialog.getByRole('checkbox', named(code)));
  }
  return { user, dialog, submit: () => user.click(dialog.getByRole('button', { name: 'اختيار الموظفين' })) };
}
const setMonth = (dialog: Awaited<ReturnType<typeof adding>>['dialog'], month: string) => fireEvent.change(dialog.getByLabelText(MONTH), { target: { value: month } });

describe('what a saved move means for a new one', () => {
  const person = (over: Partial<GroupPerson>) => ({ pay_group_id: 'a', since_month: null, next_move: null, ...over }) as GroupPerson;
  it('from the same month it is replaced, unless it is the one he is seen in or leads to the same group', () => {
    const at = person({ pay_group_id: 'b', since_month: '2027-02' });
    expect(savedMovesOf(at, '2027-02', 'c', { group: 'a', seenThen: false }).replaced).toEqual({ group: 'b', month: '2027-02' });
    expect(savedMovesOf(at, '2027-02', null, null).replaced).not.toBeNull();
    expect(savedMovesOf(at, '2027-02', 'b', null).replaced).toBeNull();
    expect(savedMovesOf(at, '2027-02', 'c', { group: 'b', seenThen: true }).replaced).toBeNull();
    // Back to the group he left before: saved for that month, and not what the reader saw.
    expect(savedMovesOf(at, '2027-02', 'c', { group: 'b', seenThen: false }).replaced).not.toBeNull();
  });
  it('from an earlier or a later month it stays', () => {
    expect(savedMovesOf(person({ pay_group_id: 'b', since_month: '2027-01' }), '2027-02', 'c', { group: 'a', seenThen: false })).toEqual({ replaced: null, earlier: { group: 'b', month: '2027-01' }, later: null });
    const next = person({ next_move: { pay_group_id: 'b', from_month: '2027-03' } });
    expect(savedMovesOf(next, '2027-02', 'c', null)).toEqual({ replaced: null, earlier: null, later: { group: 'b', month: '2027-03' } });
    expect(savedMovesOf(next, '2027-02', 'b', null).later).toBeNull();
  });
});

describe('moving out of the main group', () => {
  it('"choose all": who has a saved move from that month is left out by name, and keeps it', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    const user = await open(api, api.main.id);
    await user.click(await screen.findByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    await user.click(screen.getByRole('button', { name: 'نقل الموظف لمسير أخر' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByRole('combobox'), api.c.id);
    const held = within(await dialog.findByRole('list', { name: 'من لهم نقل محفوظ' }));
    expect(held.getAllByRole('listitem')).toHaveLength(1);
    expect(held.getByRole('listitem')).toHaveTextContent(new RegExp(`${api.one.employee_code}.*نقله المحفوظ إلى «${B}» ابتداءً من ${arMonth(api.m1)}`));
    expect(dialog.getByRole('list', { name: 'من سيُنقلون' })).not.toHaveTextContent(api.one.employee_code);
    expect(dialog.getByRole('checkbox', { name: CONFIRM })).not.toBeChecked();
    await user.click(dialog.getByRole('button', { name: 'نقل' }));
    expect(await screen.findByText(/لم يُنقل هؤلاء وبقي نقلهم المحفوظ كما هو:/)).toHaveTextContent(api.one.employee_code);
    expect(api.rowsOf(api.one.id)).toEqual([[api.b.id, api.m1]]);
    expect(api.rowsOf(api.two.id)).toEqual([[api.c.id, api.m1]]);
  });

  it('only with the checkbox is he moved; alone and without it nothing is sent', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    const { user, dialog, submit } = await leaving(api, api.main.id, [api.one.employee_code], 'move');
    await dialog.findByRole('checkbox', { name: CONFIRM });
    await submit();
    expect(await dialog.findByRole('alert')).toHaveTextContent('لكل من اخترتهم نقل محفوظ من هذا الشهر.');
    expect(api.rowsOf(api.one.id)).toEqual([[api.b.id, api.m1]]);
    await user.click(dialog.getByRole('checkbox', { name: CONFIRM }));
    await submit();
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${C}» للموظف .*${api.one.employee_code}`))).toBeInTheDocument();
    expect(api.rowsOf(api.one.id).at(-1)).toEqual([api.c.id, api.m1]);
  });

  it('another month asks again: a move before it stays, and that group pays him until then', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    const { user, dialog, submit } = await leaving(api, api.main.id, [api.one.employee_code], 'move');
    await user.click(await dialog.findByRole('checkbox', { name: CONFIRM }));
    setMonth(dialog, api.m2);
    expect(await dialog.findByText(`تدفع له «${B}» ابتداءً من ${arMonth(api.m1)} إلى نهاية ${arMonth(api.m1)} بنقل محفوظ يبقى كما هو.`)).toBeInTheDocument();
    expect(dialog.queryByRole('checkbox', { name: CONFIRM })).toBeNull();
    setMonth(dialog, api.m1);
    expect(await dialog.findByRole('checkbox', { name: CONFIRM })).toBeInTheDocument();
    setMonth(dialog, api.m2);
    await waitFor(() => expect(dialog.queryByRole('checkbox', { name: CONFIRM })).toBeNull());
    await dialog.findByText(/بنقل محفوظ يبقى كما هو/);
    await submit();
    expect(await screen.findByText(new RegExp(`${api.one.employee_code} ابتداءً من ${arMonth(api.m2)}`))).toBeInTheDocument();
    expect(api.rowsOf(api.one.id)).toEqual([[api.b.id, api.m1], [api.c.id, api.m2]]);
  });

  it('two saved moves: the second one is found too, though the list names the first alone', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    placeInGroup(api.db, api.one.id, api.main, api.m2);
    const { dialog } = await leaving(api, api.main.id, [api.one.employee_code], 'move');
    setMonth(dialog, api.m2);
    await waitFor(() => expect(dialog.getByRole('list', { name: 'من لهم نقل محفوظ' })).toHaveTextContent(`ابتداءً من ${arMonth(api.m2)}`));
  });

  it('nobody is moved while the saved moves cannot be read', async () => {
    const down = { on: false };
    const api = setup([http.get('*/v1/payroll/pay-groups/:id/members', () => (down.on ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const user = await open(api, api.main.id);
    await user.click(await screen.findByRole('checkbox', named(api.one.employee_code)));
    down.on = true;
    await user.click(screen.getByRole('button', { name: 'نقل الموظف لمسير أخر' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByRole('combobox'), api.c.id);
    expect(await dialog.findByText(/^تعذّر التأكد من النقل المحفوظ/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'نقل' }));
    expect(api.store.members).toHaveLength(0);
  });
});

it('removing: a move of a later month stays and is said; from the same month it asks; from an earlier one it is told', async () => {
  const api = setup();
  placeInGroup(api.db, api.one.id, api.c, api.now);
  placeInGroup(api.db, api.one.id, api.b, api.m2);
  const { user, dialog, submit } = await leaving(api, api.c.id, [api.one.employee_code], 'remove');
  expect(dialog.getByLabelText(MONTH)).toHaveValue(api.m1);
  expect(await dialog.findByText(`ينتقل إلى «${B}» ابتداءً من ${arMonth(api.m2)} بنقل محفوظ يبقى كما هو.`)).toBeInTheDocument();
  setMonth(dialog, api.m3);
  expect(await dialog.findByText(new RegExp(`^تدفع له «${B}» ابتداءً من ${arMonth(api.m2)} إلى نهاية ${arMonth(api.m2)}`))).toBeInTheDocument();
  setMonth(dialog, api.m2);
  await dialog.findByRole('checkbox', { name: CONFIRM });
  await submit();
  await dialog.findByRole('alert');
  expect(api.rowsOf(api.one.id)).toHaveLength(2);
  await user.click(dialog.getByRole('checkbox', { name: CONFIRM }));
  await submit();
  await waitFor(() => expect(api.rowsOf(api.one.id).at(-1)).toEqual([api.main.id, api.m2]));
});

describe('adding to a group', () => {
  it('a move of a later month: said at the name, and the result is true', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m2);
    const { dialog, submit } = await adding(api, [api.one.employee_code]);
    expect(dialog.getByRole('checkbox', named(api.one.employee_code))).toHaveAccessibleDescription(`له نقل محفوظ إلى «${B}» ابتداءً من ${arMonth(api.m2)}.`);
    await submit();
    const said = await screen.findByText(new RegExp(`^تدفع المجموعة «${C}» للموظف .*${api.one.employee_code} ابتداءً من ${arMonth(api.m1)} إلى نهاية ${arMonth(api.m1)}\\.`));
    expect(said).toHaveTextContent(`ثم تدفع له «${B}» ابتداءً من ${arMonth(api.m2)}`);
    expect(api.rowsOf(api.one.id)).toEqual([[api.b.id, api.m2], [api.c.id, api.m1]]);
  });

  it('a move of the same month: "choose all" leaves him out until the checkbox; a later month needs none', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    const { user, dialog, submit } = await adding(api, [api.two.employee_code]);
    await user.click(dialog.getByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    const held = await dialog.findByRole('list', { name: 'من لهم نقل محفوظ' });
    expect(held).toHaveTextContent(api.one.employee_code);
    expect(held).not.toHaveTextContent(api.two.employee_code);
    setMonth(dialog, api.m2);
    await waitFor(() => expect(dialog.queryByRole('list', { name: 'من لهم نقل محفوظ' })).toBeNull());
    setMonth(dialog, api.m1);
    await dialog.findByRole('checkbox', { name: CONFIRM });
    await submit();
    expect(await screen.findByText(/لم يُنقل هؤلاء وبقي نقلهم المحفوظ كما هو:/)).toHaveTextContent(api.one.employee_code);
    expect(api.rowsOf(api.one.id)).toEqual([[api.b.id, api.m1]]);
    expect(api.rowsOf(api.two.id)).toEqual([[api.c.id, api.m1]]);
  });

  it('a lost answer, then another month: he is found moved from the first one, not called "not moved" (q989-1)', async () => {
    const lost = { on: true };
    const api = setup([
      http.post('*/v1/payroll/pay-groups/:id/members', async ({ request, params }) => {
        if (!lost.on) return undefined;
        lost.on = false;
        const body = (await request.clone().json()) as { employee_id: string; from_month: string };
        api.store.members.push({ employee_id: body.employee_id, pay_group_id: String(params.id), from_month: body.from_month });
        return HttpResponse.error();
      }),
    ]);
    const { dialog, submit } = await adding(api, [api.one.employee_code]);
    await submit();
    expect(await dialog.findByText(/لم يصل رد الخادم، فلا نعرف هل نُقل هؤلاء/)).toBeInTheDocument();
    setMonth(dialog, api.m2);
    await waitFor(() => expect(dialog.queryAllByRole('status', { name: /تحميل/ })).toHaveLength(0));
    await submit();
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${C}» للموظف .*${api.one.employee_code} ابتداءً من ${arMonth(api.m1)}`))).toBeInTheDocument();
    expect(api.store.members).toHaveLength(1);
  });

  it('asks in English too', async () => {
    const api = setup();
    placeInGroup(api.db, api.one.id, api.b, api.m1);
    const user = await open(api, api.c.id, 'en');
    await user.click(await screen.findByRole('button', { name: 'Add employees' }));
    const dialog = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(dialog.getByRole('checkbox', named(api.one.employee_code))).toBeEnabled());
    await user.click(dialog.getByRole('checkbox', named(api.one.employee_code)));
    expect(await dialog.findByRole('checkbox', { name: 'Move them too; this replaces their saved move.' })).not.toBeChecked();
    expect(dialog.getByRole('list', { name: 'Who has a saved move' })).toHaveTextContent(/saved move to “Store” from/);
  });
});
