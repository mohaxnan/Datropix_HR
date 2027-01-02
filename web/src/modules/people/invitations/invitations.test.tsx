import { screen, waitFor, within } from '@testing-library/react';
import { type RequestHandler, http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { type InvitationsDb, createInvitationsHandlers, seedInvitations } from '@/mocks/invitationsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { newDraft } from '@/mocks/draftHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { openSpace } from '@/mocks/prehireHandlers';
import { createUsersDb, createUsersHandlers } from '@/mocks/usersHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeesPage } from '../EmployeesPage';
import { InvitationsPage } from './InvitationsPage';
import { type InvitationRow, NO_FILTERS, canCancel, canResend, canSend, filtersFromUrl, filtersToUrl, matchesSearch, reasonKey, unitsBelow } from './invitationsModel';

// T-0264 S4: the tracker on the mock API, which answers by the server's rules. Synthetic people only.
vi.setConfig({ testTimeout: 60_000 });

type Body = { ids?: string[]; role_codes?: string[] };
const ALL = { members: true, drafts: true };
const COUNTERS = ['قُبلت', 'بانتظار القبول', 'انتهت صلاحيتها', 'لم تُرسل'];

async function open({
  count = 22,
  prepare,
  permissions,
  extra = [],
  locale = 'ar',
  ready = true,
}: { count?: number; prepare?: (db: InvitationsDb) => void; permissions?: Permissions; extra?: RequestHandler[]; locale?: 'ar' | 'en'; ready?: boolean } = {}) {
  const people = createPeopleDb({ count });
  const users = createUsersDb({ now: () => new Date(), myCodes: new Set(['platform.role.assign', 'platform.user.read', 'people.employee.read', 'leave.request.submit']) });
  const db: InvitationsDb = { people, users, writes: true, limited: false };
  const peopleHandlers = createPeopleHandlers(people);
  seedInvitations(db);
  prepare?.(db);
  const asked: Array<{ path: string; query: URLSearchParams; body: Body | null }> = [];
  const recorder = http.all('*/v1/people/invitations*', async ({ request }) => {
    const url = new URL(request.url);
    asked.push({ path: url.pathname.replace('/v1/people/invitations', ''), query: url.searchParams, body: request.method === 'POST' ? ((await request.clone().json()) as Body) : null });
    return undefined;
  });
  const client = createMockApiClient([recorder, ...extra, ...createInvitationsHandlers(db), ...createUsersHandlers(users), ...peopleHandlers]);
  const view = renderScreen(<InvitationsPage />, { client, locale, permissions });
  if (ready) await screen.findByRole('table');
  return { db, asked, sent: (path: string) => asked.filter((one) => one.path === path && one.body), ...view };
}

const code = (i: number) => `E${1001 + i}`;
const rowOf = (i: number) => screen.getByText(code(i)).closest('tr')!;
const codes = () => within(screen.getByRole('table')).queryAllByText(/^E\d{4}$/).map((cell) => cell.textContent);
const counter = (name: string) => screen.getByRole('button', { name: new RegExp(`^${name} \\d+$`) });
const number = (name: string) => Number(counter(name).textContent!.replace(/\D/g, ''));

beforeEach(() => {
  window.history.replaceState(null, '', '/people/invitations');
  window.localStorage.clear();
});

describe('the rules of a row', () => {
  const row = (part: Partial<InvitationRow>): InvitationRow => ({
    subject: 'EMPLOYEE', id: 'a', employee_code: 'E1', name_ar: 'أحمد المثالي', name_en: 'Ahmad Almithali', org_unit_id: null, org_unit_name_ar: null, org_unit_name_en: null,
    work_location_id: null, work_location_name_ar: null, work_location_name_en: null, state: 'NEVER_INVITED', linked: false, invite: null, work_email: 'a@example.test', has_personal_email: false, ...part,
  });
  const invite: InvitationRow['invite'] = { id: 'i', kind: 'MEMBER', standing: 'PENDING', sent_at: '2027-01-01T00:00:00Z', expires_at: '2027-01-03T00:00:00Z' };

  it('offers what the server does with it, and nothing it would leave out', () => {
    const does = (one: InvitationRow, rights = ALL) => [canSend(one, rights), canResend(one, rights), canCancel(one, rights)];
    expect(does(row({}))).toEqual([true, false, false]);
    expect(does(row({ work_email: null }))).toEqual([false, false, false]);
    expect(does(row({ invite }))).toEqual([true, false, false]); // cancelled: sent anew, not again
    expect(does(row({ state: 'WAITING', invite }))).toEqual([false, true, true]);
    expect(does(row({ state: 'EXPIRED', invite }))).toEqual([true, true, true]);
    expect(does(row({ state: 'ACCEPTED', invite }))).toEqual([false, false, false]);
    expect(does(row({ subject: 'DRAFT' }))).toEqual([false, false, false]);
    expect(does(row({ subject: 'DRAFT', invite }))).toEqual([false, true, false]);
    expect(does(row({ state: 'WAITING', invite }), { members: false, drafts: true })).toEqual([false, false, false]);
    expect(does(row({ subject: 'DRAFT', state: 'WAITING', invite }), { members: true, drafts: false })).toEqual([false, false, false]);
  });

  it('finds by name in either spelling, number and work e-mail; the address keeps the filters', () => {
    expect(matchesSearch(row({}), 'احمد')).toBe(true);
    expect(matchesSearch(row({}), 'almithali ahmad')).toBe(true);
    expect(matchesSearch(row({}), 'A@EXAMPLE')).toBe(true);
    expect(matchesSearch(row({}), 'أحمد سالم')).toBe(false);
    const filters = { state: 'EXPIRED' as const, org_unit_id: '0a000000-0000-4000-8000-000000000004', work_location_id: '', q: 'سارة' };
    expect(filtersFromUrl(filtersToUrl(filters))).toEqual(filters);
    expect(filtersFromUrl('?state=NOT_DELIVERED&org_unit_id=x')).toEqual(NO_FILTERS);
    expect([...unitsBelow([{ id: 'c', parent_id: 'b' }, { id: 'b', parent_id: 'a' }, { id: 'a', parent_id: null }, { id: 'd', parent_id: null }], ['a'])].sort()).toEqual(['a', 'b', 'c']);
    expect(reasonKey('SOMETHING_NEW')).toBe('OTHER');
  });
});

describe('the list', () => {
  it('shows everybody, who has not accepted first, and each counter lists its own people', async () => {
    const { user, asked } = await open();
    await waitFor(() => expect(number('بانتظار القبول')).toBe(1));
    const total = COUNTERS.reduce((sum, name) => sum + number(name), 0);
    expect(codes()).toHaveLength(total);
    expect(codes().slice(0, 6)).toEqual([9, 13, 14, 15, 19, 20].map(code));
    for (const name of COUNTERS) {
      const expected = number(name);
      await user.click(counter(name));
      await waitFor(() => expect(codes()).toHaveLength(expected));
      expect(counter(name)).toHaveAttribute('aria-pressed', 'true');
    }
    expect(window.location.search).toBe('?state=NEVER_INVITED');
    await user.click(counter('لم تُرسل'));
    await waitFor(() => expect(codes()).toHaveLength(total));
    expect(asked.some(({ query }) => query.get('state') === 'ACCEPTED')).toBe(true);
  });

  it('says what stands behind each state, and never shows a link', async () => {
    await open({
      prepare: ({ people }) => {
        people.file.homes.set(people.employees[20]!.id, { ...people.file.homes.get(people.employees[0]!.id)!, personal_email: 'private@example.org' });
      },
    });
    expect(rowOf(9)).toHaveTextContent('صالحة حتى');
    expect(rowOf(13)).toHaveTextContent('انتهت في');
    expect(rowOf(14)).toHaveTextContent('أُلغيت آخر دعوة');
    expect(rowOf(20)).toHaveTextContent('بريد شخصي فقط');
    expect(document.body).not.toHaveTextContent('private@example.org');
    expect(document.body.innerHTML).not.toMatch(/token|invite\/accept/);
    // Who accepted is not chosen.
    expect(within(rowOf(0)).getByRole('checkbox')).toBeDisabled();
    expect(within(rowOf(0)).queryByRole('button')).toBeNull();
  });

  it('brings more people on demand, across the two parts of the list, each once', async () => {
    const { user, asked } = await open({ count: 90 });
    expect(codes()).toHaveLength(50);
    await user.click(screen.getByRole('button', { name: 'عرض المزيد' }));
    await waitFor(() => expect(codes()).toHaveLength(75));
    expect(new Set(codes()).size).toBe(75);
    expect(screen.queryByRole('button', { name: 'عرض المزيد' })).toBeNull();
    expect(asked.filter(({ path, query }) => path === '' && query.get('cursor')).length).toBe(1);
  });

  it('searches everybody the filters find, not only the people shown', async () => {
    const { user } = await open({ count: 90 });
    expect(codes()).not.toContain(code(88));
    await user.type(screen.getByRole('searchbox', { name: 'بحث' }), `${code(88)}{Enter}`);
    await waitFor(() => expect(codes()).toEqual([code(88)]));
    expect(window.location.search).toBe(`?q=${code(88)}`);
    await user.click(screen.getByRole('button', { name: 'مسح التصفية' }));
    await waitFor(() => expect(codes()).toHaveLength(50));
  });

  it('filters by state, department and place together; the counters follow the last two', async () => {
    const { user, db } = await open();
    await user.click(screen.getByRole('button', { name: 'تصفية' }));
    const panel = within(await screen.findByRole('dialog'));
    await user.selectOptions(panel.getByLabelText('الحالة'), 'لم تُرسل');
    await user.selectOptions(panel.getByLabelText('الإدارة'), await panel.findByRole('option', { name: 'العمليات' }));
    await user.click(panel.getByRole('button', { name: 'تطبيق' }));
    const units = unitsBelow(db.people.orgUnits, ['0a000000-0000-4000-8000-000000000004']);
    const expected = [14, 15, 19, 20].filter((i) => units.has(db.people.employees[i]!.org_unit_id!)).map(code);
    await waitFor(() => expect(codes()).toEqual(expected));
    await waitFor(() => expect(number('لم تُرسل')).toBe(expected.length));
    expect(screen.getByRole('button', { name: 'تصفية (2)' })).toBeInTheDocument();
  });

  it('empty, refused and failed have their own words', async () => {
    const empty = await open({ prepare: ({ people }) => void (people.employees = []), ready: false });
    await screen.findByText('لا يوجد موظفون بعد');
    empty.unmount();
    const refused = await open({ ready: false, extra: [http.get('*/v1/people/invitations', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 }))] });
    await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة');
    expect(screen.queryByRole('button', { name: 'دعوة الموظفين' })).toBeNull();
    refused.unmount();
    const down = { on: true };
    const { user } = await open({ ready: false, extra: [http.get('*/v1/people/invitations', () => (down.on ? HttpResponse.json({}, { status: 500 }) : undefined))] });
    const again = await screen.findByRole('button', { name: 'إعادة المحاولة' });
    down.on = false;
    await user.click(again);
    await screen.findByRole('table');
  });
});

describe('sending', () => {
  it('invites one person with the employee role, and he waits', async () => {
    const { user, sent, db } = await open();
    await user.click(within(rowOf(15)).getByRole('button', { name: /^إرسال دعوة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('checkbox', { name: 'موظف' })).toBeChecked();
    await user.click(dialog.getByRole('button', { name: 'إرسال الدعوات (1)' }));
    await screen.findByText('أُرسلت دعوة واحدة.');
    expect(sent('/send').at(-1)!.body).toEqual({ ids: [db.people.employees[15]!.id], role_codes: ['employee'] });
    await waitFor(() => expect(rowOf(15)).toHaveTextContent('بانتظار القبول'));
  });

  it('asks whom: a department with those below it, and says who has no work e-mail', async () => {
    const { user, sent, db } = await open({ prepare: ({ people }) => void (people.employees[20]!.org_unit_id = people.orgUnits[4]!.id) });
    await user.click(screen.getByRole('button', { name: 'دعوة الموظفين' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(await dialog.findByRole('button', { name: 'إرسال الدعوات' }));
    expect(dialog.getByText('اختر من تُرسل إليه الدعوة.')).toBeInTheDocument();
    expect(sent('/send')).toHaveLength(0);
    // Who waits is not offered; who ran out is.
    expect(dialog.queryByRole('checkbox', { name: new RegExp(code(9)) })).toBeNull();
    expect(dialog.getByRole('checkbox', { name: new RegExp(code(13)) })).toBeEnabled();
    expect(dialog.getByRole('checkbox', { name: new RegExp(code(20)) })).toBeDisabled();
    await user.selectOptions(dialog.getByLabelText(/إرسال الدعوة إلى/), 'إدارات');
    await user.click(await dialog.findByRole('checkbox', { name: /^العمليات/ }));
    expect(dialog.getByText('موظف واحد منهم بلا بريد عمل', { exact: false })).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: /^إرسال الدعوات \(/ }));
    await waitFor(() => expect(sent('/send').length).toBeGreaterThan(0));
    const units = unitsBelow(db.people.orgUnits, ['0a000000-0000-4000-8000-000000000004']);
    const expected = [13, 14, 15, 19].filter((i) => units.has(db.people.employees[i]!.org_unit_id!)).map((i) => db.people.employees[i]!.id);
    expect(expected.length).toBeGreaterThan(0);
    expect(sent('/send')[0]!.body!.ids).toEqual(expected);
  });

  it('sends more than a hundred in several calls, and says for how many no answer came', async () => {
    let calls = 0;
    const { user, sent } = await open({
      count: 200,
      prepare: ({ people }) => people.memberships.clear(),
      extra: [http.post('*/v1/people/invitations/send', () => ((calls += 1) > 1 ? HttpResponse.error() : undefined))],
    });
    await user.click(screen.getByRole('button', { name: 'دعوة الموظفين' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(await dialog.findByLabelText(/إرسال الدعوة إلى/), 'ALL');
    const go = await dialog.findByRole('button', { name: /^إرسال الدعوات \(\d+\)/ });
    const all = Number(go.textContent!.replace(/\D/g, ''));
    expect(all).toBeGreaterThan(100);
    await dialog.findByRole('checkbox', { name: 'موظف' });
    await user.click(go);
    await screen.findByText(/أُرسلت 100 دعوة/);
    expect(sent('/send').map(({ body }) => body!.ids!.length)).toEqual([100, all - 100]);
    expect(screen.getByText(new RegExp(`لم يصل جواب عن ${all - 100}`))).toBeInTheDocument();
  });

  // The server did the work, and its answer was lost on the way.
  const LOST = { 'no answer': () => HttpResponse.error(), 'a 500 without a body': () => new HttpResponse(null, { status: 500 }) };
  it.each(Object.entries(LOST))('the only call of a sending got %s: nobody is said to be left without one, and the list is read again', async (_, lost) => {
    const server = { arrived: () => {} };
    const { user, db, asked } = await open({ extra: [http.post('*/v1/people/invitations/send', () => (server.arrived(), lost()))] });
    server.arrived = () => {
      const email = db.people.file.contacts.get(db.people.employees[19]!.id)!.work_email!;
      const like = db.users.invites.find((one) => !one.revoked_at)!;
      const now = Date.now();
      db.users.invites.unshift({ ...like, id: 'lost-answer', email, created_at: new Date(now).toISOString(), expires_at: new Date(now + 48 * 3_600_000).toISOString() });
    };
    await user.click(within(rowOf(19)).getByRole('button', { name: /^إرسال دعوة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('checkbox', { name: 'موظف' });
    const reads = asked.filter(({ path }) => path === '/counts').length;
    await user.click(dialog.getByRole('button', { name: /^إرسال الدعوات/ }));
    expect(await screen.findByText(/لم يصل جواب عن شخص واحد/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.queryByText(/لم تُرسل أي دعوة/)).not.toBeInTheDocument();
    await waitFor(() => expect(rowOf(19)).toHaveTextContent('بانتظار القبول'));
    expect(asked.filter(({ path }) => path === '/counts').length).toBeGreaterThan(reads);
  });

  it.each(Object.entries(LOST))('the only call of a resend or a cancel got %s: said, and read again', async (_, lost) => {
    const { user, asked } = await open({ extra: [http.post('*/v1/people/invitations/resend', lost), http.post('*/v1/people/invitations/cancel', lost)] });
    const reads = () => asked.filter(({ path, body }) => path === '' && !body).length;
    let before = reads();
    await user.click(within(rowOf(13)).getByRole('button', { name: /^إعادة الإرسال/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إعادة إرسال الدعوة' }));
    await screen.findByText(/لم يصل جواب عن شخص واحد/);
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
    await user.click(screen.getByRole('button', { name: 'إخفاء الرسالة' }));
    await screen.findByRole('table');
    before = reads();
    await user.click(within(rowOf(9)).getByRole('button', { name: /^إجراءات دعوة/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدعوة' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إلغاء الدعوة' }));
    await screen.findByText(/لم يصل جواب عن شخص واحد/);
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
  });

  it('a refusal of the whole call stays in the dialog', async () => {
    const { user } = await open({ extra: [http.post('*/v1/people/invitations/resend', () => new HttpResponse(null, { status: 403 }))] });
    await user.click(within(rowOf(13)).getByRole('button', { name: /^إعادة الإرسال/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إعادة إرسال الدعوة' }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    expect(screen.queryByText(/لم يصل جواب/)).not.toBeInTheDocument();
  });

  it('names who was left out and why', async () => {
    const { user, db } = await open();
    await user.click(within(rowOf(15)).getByRole('checkbox'));
    await user.click(within(rowOf(19)).getByRole('checkbox'));
    await user.click(screen.getByRole('button', { name: 'إرسال دعوة (2)' }));
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('checkbox', { name: 'موظف' });
    // Somebody takes his address away meanwhile.
    db.people.file.contacts.get(db.people.employees[19]!.id)!.work_email = null;
    await user.click(dialog.getByRole('button', { name: 'إرسال الدعوات (2)' }));
    await screen.findByText('أُرسلت دعوة واحدة.');
    expect(screen.getByText(/لا يوجد بريد عمل في ملفه\.$/)).toHaveTextContent(db.people.employees[19]!.full_name_ar);
  });

  it('keeps the dialog open when the sign-in service is down', async () => {
    const { user } = await open({ extra: [http.post('*/v1/people/invitations/resend', () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: '', request_id: null, details: [] } }, { status: 503 }))] });
    await user.click(within(rowOf(13)).getByRole('button', { name: /^إعادة الإرسال/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إعادة إرسال الدعوة' }));
    expect(await dialog.findByText('خدمة الدخول غير متاحة الآن', { exact: false })).toBeInTheDocument();
  });
});

describe('sending again and cancelling', () => {
  it('an expired invitation is sent again and waits', async () => {
    const { user, db } = await open();
    await user.click(within(rowOf(13)).getByRole('button', { name: /^إعادة الإرسال/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إعادة إرسال الدعوة' }));
    await screen.findByText('أُعيد إرسال دعوة واحدة.');
    await waitFor(() => expect(rowOf(13)).toHaveTextContent('بانتظار القبول'));
    const mail = db.people.file.contacts.get(db.people.employees[13]!.id)!.work_email;
    expect(db.users.invites.filter(({ email }) => email === mail).map((one) => Boolean(one.revoked_at))).toEqual([false, true]);
  });

  it('several at once: each action takes those it can', async () => {
    const { user, sent, db } = await open();
    expect(screen.getByRole('button', { name: 'إعادة إرسال (0)' })).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    await user.click(screen.getByRole('button', { name: 'إعادة إرسال (2)' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إعادة إرسال دعوتين' }));
    await screen.findByText('أُعيد إرسال دعوتين.');
    expect(sent('/resend')[0]!.body!.ids).toEqual([9, 13].map((i) => db.people.employees[i]!.id));
  });

  it('cancels from the menu of the row', async () => {
    const { user } = await open();
    await user.click(within(rowOf(9)).getByRole('button', { name: /^إجراءات دعوة/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدعوة' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إلغاء الدعوة' }));
    await screen.findByText('أُلغيت دعوة واحدة.');
    await waitFor(() => expect(rowOf(9)).toHaveTextContent('أُلغيت آخر دعوة'));
  });

  it('a new employee still being entered: sent again and cancelled here, first invited from his draft', async () => {
    const { user, db } = await open({
      prepare: ({ people }) => {
        people.drafts.drafts.push(newDraft(people, { step: 'job', first_name_ar: 'ريم', family_name_ar: 'النموذجي' }), newDraft(people, { step: 'job', first_name_ar: 'ياسر' }));
        openSpace(people.prehire!, people.drafts.drafts[0]!.id, 'new.hire@example.test', ['PERSONAL']);
      },
    });
    const [invited, fresh] = db.people.drafts.drafts;
    expect(screen.getByRole('link', { name: 'فتح المسودة: ياسر' })).toHaveAttribute('href', `/people/employee-drafts/${fresh!.id}`);
    await user.click(screen.getByRole('button', { name: 'إجراءات دعوة ريم النموذجي' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدعوة' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/يُغلق ملفه/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إلغاء الدعوة' }));
    await screen.findByText('أُلغيت دعوة واحدة.');
    expect(db.people.prehire!.spaces.find(({ space }) => space.draft_id === invited!.id)!.space.status).toBe('CLOSED');
  });
});

describe('rights and language', () => {
  it('a reader only reads', async () => {
    await open({ permissions: grantedPermissions([PERMISSION.employeeRead]), prepare: (db) => Object.assign(db, { writes: false, limited: true }) });
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: 'دعوة الموظفين' })).toBeNull();
    expect(screen.getByText(/تستطيع عرض الدعوات فقط/)).toBeInTheDocument();
    expect(screen.getByText(/لمن تملك صلاحية رؤيتهم فقط/)).toBeInTheDocument();
  });

  it('who enters employees but gives no roles adds the e-mail, and does not invite', async () => {
    await open({ permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]) });
    expect(screen.queryByRole('button', { name: 'دعوة الموظفين' })).toBeNull();
    expect(within(rowOf(15)).queryByRole('button')).toBeNull();
    expect(within(rowOf(20)).getByRole('link', { name: /^إضافة بريد العمل/ })).toBeInTheDocument();
  });

  it('reads in English', async () => {
    await open({ locale: 'en' });
    expect(screen.getByRole('heading', { level: 1, name: 'Employee invitations' })).toBeInTheDocument();
    expect(rowOf(13)).toHaveTextContent('Expired');
    expect(document.body.textContent).not.toMatch(/invitations\.|[؀-ۿ]/);
  });

  it('is opened from the menu of the employee list', async () => {
    const { user } = renderScreen(<EmployeesPage />, { client: createMockApiClient(createPeopleHandlers(createPeopleDb({ count: 3 }))) });
    await user.click(await screen.findByRole('button', { name: 'المزيد' }));
    await user.click(await screen.findByRole('menuitem', { name: 'دعوات الموظفين' }));
    expect(window.location.pathname).toBe('/people/invitations');
  });
});
