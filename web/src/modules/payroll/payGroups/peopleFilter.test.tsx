import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, payGroupsOf, placeInGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { GroupSettingsPage } from './GroupSettingsPage';
import { peopleQuery, unitLabels } from './peopleFilterModel';

// Whom the list of a group's people shows, and why somebody cannot be moved (T-0280 S6b).
vi.setConfig({ testTimeout: 20_000 });

const LIVE = MOCK_LEGAL_ENTITIES[0]!;
const MANAGER = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead];
const failed = (status: number, code: string) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [] } }, { status });

/** A factory group that pays the first five people of the entity since last month. */
function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 16 });
  const payroll = createPayrollDb({ people });
  const thisMonth = monthOf(payroll.today);
  const group = addPayGroup(payroll, { legal_entity_id: LIVE.id, name_ar: 'عمال المصنع' });
  const all = people.employees.filter((one) => one.legal_entity_id === LIVE.id && !one.end_date);
  const members = all.slice(0, 5);
  for (const one of members) placeInGroup(payroll, one.id, group, shiftMonth(thisMonth, -1));
  const asked: URLSearchParams[] = [];
  const reads: string[] = [];
  const client = createMockApiClient([
    http.get('*/v1/payroll/pay-groups/:id/members', ({ request }) => {
      asked.push(new URL(request.url).searchParams);
      return undefined;
    }),
    http.get('*/v1/people/:list', ({ params }) => {
      reads.push(String(params.list));
      return undefined;
    }),
    ...first,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  return { client, people, payroll, group, all, members, asked, reads, thisMonth, store: payGroupsOf(payroll) };
}

async function open(api: ReturnType<typeof setup>, permissions: string[] = MANAGER, locale?: 'en') {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id, 'people'));
  const view = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: grantedPermissions(permissions), ...(locale ? { locale } : {}) });
  await screen.findByRole('table');
  return view;
}
type User = Awaited<ReturnType<typeof open>>['user'];
const codes = () => screen.getAllByText(/^#/).map((one) => one.textContent!.slice(1));
async function openFilter(user: User) {
  await user.click(screen.getByRole('button', { name: /^تصفية/ }));
  const panel = within(await screen.findByRole('dialog', { name: 'تصفية الموظفين' }));
  await waitFor(() => expect(panel.queryByText('جارٍ تحميل بقية الخيارات…')).toBeNull());
  return panel;
}
const part = (panel: Awaited<ReturnType<typeof openFilter>>, name: string) => panel.getByRole('button', { name: new RegExp(`^${name}`) });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('what is asked of the server', () => {
  it('each fact under its own name, its values with commas; an empty one is left out', () => {
    expect(peopleQuery({ department: ['a', 'NONE'], businessUnit: ['b'], location: ['c'], nationality: ['NON_SAUDI'], employmentKind: ['PART_TIME'], insurance: ['NOT_REGISTERED'], payment: [] })).toEqual({
      org_unit_id: 'a,NONE',
      business_unit_id: 'b',
      work_location_id: 'c',
      nationality: 'NON_SAUDI',
      employment_type: 'PART_TIME',
      insurance: 'NOT_REGISTERED',
    });
  });

  it('two departments of the same name are told apart by the one above them', () => {
    const labels = unitLabels([
      { id: '1', parent_id: null, name: 'Sales' },
      { id: '2', parent_id: '1', name: 'Support' },
      { id: '3', parent_id: '4', name: 'Support' },
      { id: '4', parent_id: null, name: 'Plant' },
    ]);
    expect([...labels.values()]).toEqual(['Sales', 'Support · Sales', 'Support · Plant', 'Plant']);
  });
});

describe('the filters of the list', () => {
  it('reads the choices when the panel opens, asks for what is ticked at once, and says it with a way out', async () => {
    const api = setup();
    const { user } = await open(api);
    expect(api.reads).not.toContain('business-units');
    const unit = api.people.orgUnits.find(({ id }) => id === api.members[0]!.org_unit_id)!;
    const panel = await openFilter(user);
    // The parts are closed: a company has many departments.
    expect(panel.queryByRole('checkbox')).toBeNull();
    await user.click(part(panel, 'القسم'));
    await user.click(panel.getByRole('checkbox', { name: new RegExp(`^${unit.name_ar}`) }));
    await user.click(part(panel, 'الجنسية'));
    await user.click(panel.getByRole('checkbox', { name: 'غير السعوديين' }));
    await user.click(panel.getByRole('checkbox', { name: 'السعودية' }));
    const before = api.asked.length;
    await user.click(panel.getByRole('button', { name: 'تطبيق' }));
    await waitFor(() => expect(api.asked.length).toBe(before + 1));
    expect(Object.fromEntries(api.asked.at(-1)!)).toMatchObject({ who: 'MEMBERS', org_unit_id: unit.id, nationality: 'NON_SAUDI,SAU' });
    await waitFor(() => expect(codes()).toEqual(api.members.filter((one) => one.org_unit_id === unit.id).map((one) => one.employee_code).sort()));
    expect(screen.getByText(/^نتائج البحث في/)).toBeInTheDocument();

    const chips = within(screen.getByRole('list', { name: 'التصفية الحالية' }));
    expect(chips.getByRole('button', { name: `أزل التصفية: القسم: ${unit.name_ar}` })).toBeInTheDocument();
    await user.click(chips.getByRole('button', { name: 'أزل التصفية: الجنسية: السعودية' }));
    await waitFor(() => expect(api.asked.at(-1)!.get('nationality')).toBe('NON_SAUDI'));
    await user.click(screen.getByRole('button', { name: 'إزالة كل الفلاتر' }));
    await waitFor(() => expect(codes()).toHaveLength(5));
    expect(screen.queryByRole('list', { name: 'التصفية الحالية' })).toBeNull();
    expect(screen.getByRole('button', { name: /^تصفية/ })).toHaveFocus();
  });

  it('has the seven parts; a long one has a search', async () => {
    const api = setup();
    const { user } = await open(api);
    const panel = await openFilter(user);
    for (const name of ['وحدة العمل', 'القسم', 'الجنسية', 'الموقع أو الفرع', 'نوع الوظيفة', 'التأمينات الاجتماعية', 'طريقة الدفع']) expect(part(panel, name)).toBeInTheDocument();
    await user.click(part(panel, 'الجنسية'));
    await user.type(panel.getByRole('searchbox', { name: 'ابحث في: الجنسية' }), 'مصر');
    expect(panel.getAllByRole('checkbox').map((box) => box.closest('label')!.textContent)).toEqual(['مصر']);
    await user.click(part(panel, 'وحدة العمل'));
    expect(panel.getByRole('checkbox', { name: 'قطاع المشاريع (موقوف)' })).toBeInTheDocument();
  });

  it('nobody matches: said as the filter, not as an empty group', async () => {
    const api = setup();
    const { user } = await open(api);
    const panel = await openFilter(user);
    await user.click(part(panel, 'الجنسية'));
    // Further down than the first ten.
    await user.type(panel.getByRole('searchbox', { name: 'ابحث في: الجنسية' }), 'اليابان');
    await user.click(panel.getByRole('checkbox', { name: 'اليابان' }));
    await user.click(panel.getByRole('button', { name: 'تطبيق' }));
    expect(await screen.findByText('لا أحد يطابق التصفية الحالية.')).toBeInTheDocument();
  });

  it('a list this reader may not read has no part; one that failed is said and read again', async () => {
    let broken = true;
    const api = setup([
      http.get('*/v1/people/business-units', () => failed(403, 'FORBIDDEN')),
      http.get('*/v1/people/work-locations', () => (broken ? failed(500, 'INTERNAL') : undefined)),
    ]);
    const { user } = await open(api);
    const panel = await openFilter(user);
    expect(await panel.findByRole('alert')).toHaveTextContent('تعذّر تحميل بعض خيارات التصفية.');
    expect(panel.queryByRole('button', { name: /^وحدة العمل/ })).toBeNull();
    expect(panel.queryByRole('button', { name: /^الموقع/ })).toBeNull();
    broken = false;
    await user.click(panel.getByRole('button', { name: 'إعادة المحاولة' }));
    expect(await panel.findByRole('button', { name: /^الموقع/ })).toBeInTheDocument();
    expect(panel.queryByRole('alert')).toBeNull();
  });

  it('works the same where people are chosen for the group, and who was chosen stays chosen, by name and with a way out', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('button', { name: 'إضافة موظفين' }));
    const picker = within(await screen.findByRole('dialog', { name: 'إختر الموظفين' }));
    const all = await picker.findByRole('checkbox', { name: 'اختيار كل من في القائمة' });
    await waitFor(() => expect(all).toBeEnabled());
    const first = picker.getAllByRole('checkbox')[1]!;
    const name = first.getAttribute('aria-label')!;
    await user.click(first);
    expect(picker.queryByText(/^عدد من اخترتهم وليسوا/)).toBeNull();
    expect(picker.getByText('عدد المختارين: 1')).toBeInTheDocument();
    await user.click(picker.getByRole('button', { name: /^تصفية/ }));
    const panel = within(await screen.findByRole('dialog', { name: 'تصفية الموظفين' }));
    await user.click(part(panel, 'التأمينات الاجتماعية'));
    await user.click(panel.getByRole('checkbox', { name: 'له أجر مسجل في التأمينات' }));
    await user.click(panel.getByRole('button', { name: 'تطبيق' }));
    await waitFor(() => expect(Object.fromEntries(api.asked.at(-1)!)).toMatchObject({ who: 'OTHERS', insurance: 'REGISTERED' }));
    expect(screen.getByRole('dialog', { name: 'إختر الموظفين' })).toBeInTheDocument();
    expect(picker.getByText('عدد المختارين: 1')).toBeInTheDocument();
    // He is not among those on screen and would still be moved.
    expect(await picker.findByText('عدد من اخترتهم وليسوا في القائمة المعروضة: 1')).toBeInTheDocument();
    expect(within(picker.getByRole('list', { name: 'من سيُنقلون' })).getByRole('listitem')).toHaveTextContent(`${name} (ليس في القائمة المعروضة)`);
    await user.click(picker.getByRole('button', { name: 'إلغاء اختيارهم' }));
    expect(picker.queryByText(/^عدد المختارين/)).toBeNull();
    expect(picker.queryByRole('list', { name: 'من سيُنقلون' })).toBeNull();
  });

  it('the list says how many of the group are chosen, and how many of them are filtered out', async () => {
    const api = setup();
    const { user } = await open(api);
    const box = (code: string) => screen.getByRole('checkbox', { name: new RegExp(code) });
    const [one, two] = api.members as [(typeof api.members)[number], (typeof api.members)[number]];
    await user.click(box(one.employee_code));
    await user.click(box(two.employee_code));
    expect(screen.getByText('عدد المختارين: 2 من 5')).toBeInTheDocument();
    await user.type(screen.getByRole('searchbox', { name: 'ابحث عن الموظف' }), two.employee_code);
    expect(await screen.findByText('عدد من اخترتهم وليسوا في القائمة المعروضة: 1')).toBeInTheDocument();
    expect(screen.getByText('عدد المختارين: 2')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إلغاء اختيارهم' }));
    expect(screen.getByText('عدد المختارين: 1')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إلغاء الاختيار' }));
    expect(screen.queryByText(/^عدد المختارين/)).toBeNull();
    expect(box(two.employee_code)).not.toBeChecked();
  });
});

describe('why somebody cannot be moved', () => {
  it('leaves before, or has a later move with no month before it', async () => {
    const api = setup();
    const [leaving, moved] = api.members as [(typeof api.members)[number], (typeof api.members)[number]];
    const next = shiftMonth(api.thisMonth, 1);
    // The main group has a run of this month, so next month is the first one that works.
    leaving.end_date = `${api.thisMonth}-28`;
    const other = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'السائقون' });
    placeInGroup(api.payroll, moved.id, other, next);
    await open(api);
    const box = (code: string) => screen.getByRole('checkbox', { name: new RegExp(code) });
    expect(box(leaving.employee_code)).toBeDisabled();
    expect(box(leaving.employee_code)).toHaveAccessibleDescription('تنتهي خدمته قبل أول شهر يمكن نقله فيه إلى «المجموعة الأساسية».');
    expect(box(moved.employee_code)).toBeDisabled();
    expect(box(moved.employee_code)).toHaveAccessibleDescription(/^له نقل محفوظ إلى «السائقون» ابتداءً من .+\. لا شهر متاح لنقله إلى «المجموعة الأساسية» قبل نقله المحفوظ\.$/);
    expect(box(api.members[2]!.employee_code)).toBeEnabled();
  });

  it('while the month the group runs next is not known, no other one can be asked for, so the limit is never a wrong one', async () => {
    let answer = () => {};
    const waiting = new Promise<void>((resolve) => (answer = resolve));
    const api = setup([http.get('*/v1/payroll/pay-groups/:id/members', async () => void (await waiting))]);
    Object.assign(api.store, { manageAllowed: false, filesAllowed: false });
    window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id, 'people'));
    renderScreen(<GroupSettingsPage />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    expect(await screen.findByLabelText('الشهر')).toBeDisabled();
    answer();
    await waitFor(() => expect(screen.getByLabelText('الشهر')).toBeEnabled());
    expect(screen.getByLabelText('الشهر')).toHaveAttribute('max', api.thisMonth);
  });

  it('who may neither run payroll nor read files sees no reason, and no month after the one that runs next', async () => {
    const api = setup();
    api.members[0]!.end_date = `${api.thisMonth}-28`;
    Object.assign(api.store, { manageAllowed: false, filesAllowed: false });
    await open(api, [PERMISSION.payrollRunRead]);
    expect(codes()).toHaveLength(5);
    expect(screen.queryByText(/تنتهي خدمته|لا يمكن نقله/)).toBeNull();
    const month = screen.getByLabelText('الشهر');
    expect(month).toHaveAttribute('max', api.thisMonth);
    const before = api.asked.length;
    fireEvent.change(month, { target: { value: shiftMonth(api.thisMonth, 1) } });
    expect(await screen.findByText(/^تستطيع عرض الأشهر إلى .+ فقط\./)).toBeInTheDocument();
    expect(api.asked).toHaveLength(before);
    // An earlier month is his to see, and the limit stays where it was.
    fireEvent.change(month, { target: { value: shiftMonth(api.thisMonth, -1) } });
    await waitFor(() => expect(api.asked.at(-1)!.get('month')).toBe(shiftMonth(api.thisMonth, -1)));
    expect(screen.queryByText(/^تستطيع عرض الأشهر/)).toBeNull();
    expect(screen.getByLabelText('الشهر')).toHaveAttribute('max', api.thisMonth);
  });
});
