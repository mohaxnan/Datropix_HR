import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, payGroupsOf, teamOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { GroupSettingsPage } from './GroupSettingsPage';
import { approvalProblems, isUnknown, managerProblems, moved, refusedRows, sameManagers } from './teamModel';

vi.setConfig({ testTimeout: 20_000 });

type Member = Schemas['Member'];
const member = (n: number, name: string, status: Member['status'] = 'ACTIVE', withRecord = true): Member => ({
  membership_id: `a0000000-0000-4000-8000-00000000000${n}`,
  user_id: `b0000000-0000-4000-8000-00000000000${n}`,
  status,
  created_at: '2026-01-01T08:00:00Z',
  roles: [],
  employee: withRecord ? { id: `c0000000-0000-4000-8000-00000000000${n}`, employee_code: `E-${n}`, full_name_ar: name, full_name_en: `Person ${n}` } : null,
});
const ALI = member(1, 'علي المثالي');
const BADR = member(2, 'بدر المثالي');
const HIND = member(3, 'هند المثالية');
const GONE = member(4, 'وليد المثالي', 'SUSPENDED');
const GUEST = member(5, '', 'ACTIVE', false);
const EVERYBODY = [ALI, BADR, HIND, GONE, GUEST];
const [a, b, c, gone] = [ALI, BADR, HIND, GONE].map(({ membership_id: id }) => id) as [string, string, string, string];

const APPROVERS = 'المعتمدون بالترتيب';
const SAVE = 'حفظ التغييرات';
const failed = (status: number, code: string) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [] } }, { status });

function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 3 });
  const payroll = createPayrollDb({ people });
  const store = payGroupsOf(payroll);
  store.directory = () => EVERYBODY;
  const group = addPayGroup(payroll, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'عمال المصنع' });
  const team = teamOf(payroll, group.id);
  const sent: Array<{ list: string; body: unknown }> = [];
  const note = (list: string) =>
    http.put(`*/v1/payroll/pay-groups/:id/${list}`, async ({ request }) => {
      sent.push({ list, body: await request.clone().json() });
      return undefined;
    });
  const client = createMockApiClient([
    note('approval'),
    note('managers'),
    ...first,
    // The page asks the group who can be chosen, never for the users of the company.
    http.get('*/v1/access/users', () => failed(403, 'FORBIDDEN')),
    http.get('*/v1/approvals/request-types', () => HttpResponse.json({ items: [{ id: 't1', code: 'payroll_run', active: true }] })),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  return { client, store, team, group, sent };
}

async function open(api: ReturnType<typeof setup>, codes: string[] = [PERMISSION.payrollRunRead, PERMISSION.approvalsTypeManage]) {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id, 'roles'));
  const view = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: grantedPermissions(codes) });
  await screen.findByRole('heading', { level: 2, name: 'سلسلة موافقات المسير' });
  return view;
}

const chain = () => within(screen.getByRole('list', { name: APPROVERS }));
const names = () => chain().getAllByRole('button', { name: /^المعتمد \d+:/ }).map((one) => one.getAttribute('aria-label')!.replace(/^المعتمد \d+: /, ''));
const save = () => screen.getByRole('button', { name: SAVE });
type User = Awaited<ReturnType<typeof open>>['user'];
async function choose(user: User, search: string) {
  await user.type(await screen.findByRole('combobox', { name: /^ابحث عن شخص/ }), `${search}{Enter}`);
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/pay-groups'));
afterEach(() => vi.restoreAllMocks());

describe('the approvers of a pay group (T-0250 S3, T-0280 S1b)', () => {
  it('switched off, the path of the company applies and the list stays', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [a, b] });
    await open(api);
    expect(screen.getByRole('switch', { name: 'يجب الموافقة على مسير الرواتب' })).not.toBeChecked();
    expect(screen.getByText(/يمر مسير هذه المجموعة بمسار موافقات الشركة|فيمر مسير هذه المجموعة/)).toBeInTheDocument();
    expect(await screen.findByRole('link', { name: 'عرض مسار الموافقة وتعديله' })).toHaveAttribute('href', expect.stringContaining('t1'));
    expect(names()).toEqual(['علي المثالي', 'بدر المثالي']);
    expect(screen.queryByRole('button', { name: SAVE })).toBeNull();
  });

  it('switched on, somebody added and moved with the keyboard: saved in that order against the version read', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [a, b], version: 7 });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(screen.getByRole('button', { name: 'إضافة معتمد' }));
    const list = await screen.findByRole('listbox');
    // Who is in the list already and who has no access are not offered; a user without an employee file is.
    expect(within(list).getAllByRole('option')).toHaveLength(2);
    await choose(user, 'هند');
    screen.getByRole('button', { name: /^ترتيب هند المثالية: 3 من 3/ }).focus();
    await user.keyboard('{ArrowUp}');
    expect(names()).toEqual(['علي المثالي', 'هند المثالية', 'بدر المثالي']);
    expect(screen.getByText('هند المثالية الآن رقم 2 من 3.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^ترتيب هند المثالية: 2 من 3/ })).toHaveFocus();
    await user.keyboard('{Enter}');
    await user.click(await screen.findByRole('button', { name: 'انقله إلى أعلى' }));
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ list: 'approval', body: { approval_required: true, approver_membership_ids: [c, a, b], expected_version: 7 } }]);
    expect(screen.queryByRole('button', { name: SAVE })).toBeNull();
  });

  it('switched on with nobody, or with a row nobody was chosen for, nothing is sent', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(save());
    expect(await screen.findByText('أضف معتمدًا واحدًا على الأقل، أو أوقف الموافقة.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إضافة معتمد' }));
    await user.keyboard('{Escape}');
    await user.click(save());
    expect(screen.getByRole('button', { name: 'المعتمد 1: اختر الشخص' })).toHaveAccessibleDescription('اختر الشخص، أو احذف الصف.');
    expect(api.sent).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('somebody without access is said so, and must go before the switch is turned on', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [gone, a] });
    const { user } = await open(api);
    expect(screen.getByText(/^لم يعد له دخول إلى النظام\. خطوته/)).toBeInTheDocument();
    await user.click(screen.getByRole('switch'));
    await user.click(save());
    expect(await screen.findByText('لم يعد له دخول إلى النظام. اختر غيره أو احذف الصف.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'حذف وليد المثالي' }));
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.team).toMatchObject({ on: true, approvers: [a] });
  });

  it('two people at once: what the other saved is shown, and nothing is written over it before the reader decides', async () => {
    const api = setup();
    Object.assign(api.team, { on: true, approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('button', { name: 'إضافة معتمد' }));
    await choose(user, 'هند');
    Object.assign(api.team, { approvers: [b], version: api.team.version + 1 });
    await user.click(save());
    const box = within(await screen.findByRole('alert'));
    expect(box.getByText(/^غيّر شخص آخر هذه القائمة/)).toBeInTheDocument();
    expect(box.getAllByRole('listitem').map((row) => row.textContent)).toEqual(['بدر المثالي']);
    expect(api.team.approvers).toEqual([b]);
    expect(screen.queryByRole('button', { name: SAVE })).toBeNull();
    expect(names()).toEqual(['علي المثالي', 'هند المثالية']);
    await user.click(box.getByRole('button', { name: 'احفظ تغييري مكانه' }));
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.team.approvers).toEqual([a, c]);
  });

  it('two people at once: the reader may keep what the other saved', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    Object.assign(api.team, { approvers: [b], version: api.team.version + 1 });
    await user.click(save());
    await user.click(await screen.findByRole('button', { name: 'أبقِ المحفوظ واترك تغييري' }));
    expect(names()).toEqual(['بدر المثالي']);
    expect(screen.getByRole('switch')).not.toBeChecked();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('a change of the managers alone does not stand in the way of the approvers', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    Object.assign(api.team, { managers: [{ membership_id: b, role: 'RUN_VIEWER' }], version: api.team.version + 1 });
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.team).toMatchObject({ on: true, managers: [{ membership_id: b, role: 'RUN_VIEWER' }] });
    expect(screen.getByRole('button', { name: 'زميل العمل 1: بدر المثالي' })).toBeInTheDocument();
  });

  it('a lost answer: saved is said when it was saved, not saved when it was not, not known when nothing can be read', async () => {
    const lose = { how: 'after' as 'after' | 'before' | 'all' | 'no' };
    const api = setup([
      http.put('*/v1/payroll/pay-groups/:id/approval', async ({ request }) => {
        if (lose.how === 'no') return undefined;
        const body = (await request.clone().json()) as Schemas['PayGroupApprovalInput'];
        if (lose.how === 'after') Object.assign(api.team, { on: body.approval_required, version: api.team.version + 1 });
        return HttpResponse.error();
      }),
      http.get('*/v1/payroll/pay-groups/:id/people', () => (lose.how === 'all' ? HttpResponse.error() : undefined)),
    ]);
    Object.assign(api.team, { approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();

    lose.how = 'before';
    await user.click(screen.getByRole('switch'));
    await user.click(save());
    expect(await screen.findByText(/^انقطع الاتصال ولم يُحفظ التغيير/)).toBeInTheDocument();
    lose.how = 'all';
    await user.click(save());
    expect(await screen.findByText(/فلا نعرف هل حُفظ التغيير/)).toBeInTheDocument();
    lose.how = 'no';
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.team.on).toBe(false);
  });

  it('leaving with unsaved changes asks first', async () => {
    const api = setup();
    Object.assign(api.team, { approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(screen.getByRole('link', { name: 'البيانات' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'ابقَ في الصفحة' }));
    expect(screen.getByRole('switch')).toBeChecked();
    await user.click(screen.getByRole('link', { name: 'البيانات' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'اخرج دون حفظ' }));
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'سلسلة موافقات المسير' })).toBeNull());
    expect(api.team.on).toBe(false);
  });

  it('the server refuses: the choice stays and the reason is said', async () => {
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/approval', () => failed(403, 'FORBIDDEN'))]);
    Object.assign(api.team, { approvers: [a] });
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(save());
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByRole('switch')).toBeChecked();
    expect(save()).toBeEnabled();
  });
});

describe('who may not open approval requests (q984-2)', () => {
  it('is shown with the reason and cannot be chosen as approver, but as a manager', async () => {
    const api = setup();
    api.store.cannotDecide.add(b);
    const { user } = await open(api);
    await user.click(screen.getByRole('switch'));
    await user.click(screen.getByRole('button', { name: 'إضافة معتمد' }));
    const badr = within(await screen.findByRole('listbox')).getByRole('option', { name: /بدر المثالي/ });
    expect(badr).toHaveAttribute('aria-disabled', 'true');
    expect(badr).toHaveTextContent('لا يستطيع فتح طلبات الموافقة، فلا يكون معتمدًا.');
    await choose(user, 'بدر');
    await user.click(badr);
    expect(names()).toEqual(['اختر الشخص']);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: 'إضافة زميل عمل' }));
    await choose(user, 'بدر');
    expect(screen.getByRole('button', { name: 'زميل العمل 1: بدر المثالي' })).toBeInTheDocument();
  });

  it('who lost the right since is said so, and the refusal of the server stands at his row', async () => {
    const api = setup();
    Object.assign(api.team, { on: true, approvers: [a, b] });
    const { user } = await open(api);
    await user.click(screen.getByRole('button', { name: 'حذف علي المثالي' }));
    // He loses it while the page is open.
    api.store.cannotDecide.add(b);
    await user.click(save());
    expect(await screen.findByText('لا يستطيع فتح طلبات الموافقة، فلا يكون معتمدًا.')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('السبب مكتوب عند الصف');
    expect(api.team.approvers).toEqual([a, b]);
  });

  it('says who decides on a run that the only approver sent himself (q988-3)', async () => {
    const api = setup();
    Object.assign(api.team, { on: true, approvers: [a] });
    api.store.cannotDecide.add(a);
    await open(api);
    expect(screen.getByText(/وإن كان من أرسل المسير هو المعتمد الوحيد، قرّر فيه مسؤول الموارد البشرية/)).toBeInTheDocument();
    expect(screen.getByText(/^لا يستطيع الآن فتح طلبات الموافقة\. خطوته/)).toBeInTheDocument();
  });
});

describe('the payroll managers of a pay group', () => {
  it('stand in the order that was saved', async () => {
    const api = setup();
    Object.assign(api.team, { managers: [{ membership_id: c, role: 'PAYMENT_OFFICER' }, { membership_id: a, role: 'PAYROLL_ADMIN' }] });
    await open(api);
    expect(screen.getAllByRole('button', { name: /^زميل العمل \d/ }).map((one) => one.getAttribute('aria-label'))).toEqual(['زميل العمل 1: هند المثالية', 'زميل العمل 2: علي المثالي']);
  });

  it('a colleague needs a person and a role; saved, he is in the list', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('button', { name: 'إضافة زميل عمل' }));
    await choose(user, 'E-2');
    await user.click(save());
    const role = screen.getByRole('combobox', { name: 'دور بدر المثالي' });
    expect(role).toHaveAccessibleDescription('اختر الدور.');
    await user.selectOptions(role, 'المسؤول عن الدفع');
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ list: 'managers', body: { managers: [{ membership_id: b, role: 'PAYMENT_OFFICER' }], expected_version: 1 } }]);
  });

  it('a role that this reader may not give is neither offered nor taken by him', async () => {
    const api = setup();
    api.store.assigns = ['RUN_VIEWER', 'PAYROLL_ACCOUNTANT'];
    Object.assign(api.team, { managers: [{ membership_id: a, role: 'PAYROLL_ADMIN' }, { membership_id: b, role: 'RUN_VIEWER' }] });
    await open(api);
    const list = within(screen.getByRole('list', { name: 'مدراء المسير' }));
    expect(list.getByText('مشرف مسير الرواتب')).toBeInTheDocument();
    expect(list.queryByRole('button', { name: 'حذف علي المثالي' })).toBeNull();
    expect(list.getByRole('button', { name: 'حذف بدر المثالي' })).toBeInTheDocument();
    expect(within(list.getByRole('combobox', { name: 'دور بدر المثالي' })).getAllByRole('option')).toHaveLength(2);
    expect(screen.getByText(/^لا تستطيع إعطاء دور أو سحبه/)).toBeInTheDocument();
  });

  it('what each role may do comes from the server', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('button', { name: 'عن الأدوار' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'عن الأدوار' }));
    expect(dialog.getAllByRole('heading', { level: 3 })).toHaveLength(5);
    const payer = within(dialog.getByRole('region', { name: 'المسؤول عن الدفع' }));
    expect(payer.getAllByRole('listitem').map((one) => one.textContent)).toEqual(['عرض المسير وقسائم الرواتب والمدفوعات', 'تسجيل صرف الرواتب واستلامها، والتراجع عنه', 'تسجيل ما صُرف يدويًا خارج مسير مقفل، والتراجع عنه']);
  });
});

describe('who may change them', () => {
  it('a reader without the rights sees both lists without any control', async () => {
    const api = setup();
    Object.assign(api.store, { mayApproval: false, mayReviewer: false, assigns: [] });
    Object.assign(api.team, { on: true, approvers: [a, gone], managers: [{ membership_id: b, role: 'RUN_EXECUTOR' }] });
    await open(api, [PERMISSION.payrollRunRead]);
    expect(chain().getAllByRole('listitem').map((row) => row.textContent)).toEqual([expect.stringContaining('علي المثالي'), expect.stringMatching(/وليد المثالي.*لم يعد له دخول/)]);
    expect(screen.getByText('منفذ مسير الرواتب')).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.getAllByRole('button').map((one) => one.textContent)).toEqual(['عن الأدوار']);
  });

  it('when the server does not give the list, nobody new is chosen, but the order changes and rows go', async () => {
    const api = setup([http.get('*/v1/payroll/pay-groups/:id/candidates', () => failed(403, 'FORBIDDEN'))]);
    Object.assign(api.team, { on: true, approvers: [a, b] });
    const { user } = await open(api);
    expect(await screen.findByText(/^لا تستطيع الآن اختيار شخص جديد هنا/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إضافة معتمد' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'حذف علي المثالي' }));
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.team.approvers).toEqual([b]);
  });
});

describe('the rules behind the page', () => {
  const row = (id: string, active = true) => ({ key: id || 'new', id, employee: null, active, canDecide: true });
  it('moves a row and leaves the order of the others', () => {
    expect(moved(['a', 'b', 'c', 'd'], 0, 2)).toEqual(['b', 'c', 'a', 'd']);
    expect(moved(['a', 'b', 'c', 'd'], 3, 0)).toEqual(['d', 'a', 'b', 'c']);
  });
  it('somebody without access may stay when the switch alone is turned off', () => {
    const saved = { on: true, rows: [row('x', false)] };
    expect(approvalProblems({ ...saved, on: false }, saved).rows.size).toBe(0);
    expect(approvalProblems(saved, saved).rows.get('x')).toBe('gone');
    expect(approvalProblems({ on: false, rows: [row('x', false), row('y')] }, saved).rows.get('x')).toBe('gone');
  });
  it('a manager without access may stay as he was, not with another role', () => {
    const saved = [{ ...row('x', false), role: 'RUN_VIEWER' as const }];
    expect(managerProblems(saved, saved).size).toBe(0);
    expect(managerProblems([{ ...saved[0]!, role: 'RUN_EXECUTOR' }], saved).get('x')).toBe('gone');
  });
  it('the order of managers is a change: the server keeps it (q984-6)', () => {
    const [one, two] = [{ ...row('x'), role: 'RUN_VIEWER' as const }, { ...row('y'), role: 'RUN_VIEWER' as const }];
    expect(sameManagers([one, two], [two, one])).toBe(false);
    expect(sameManagers([one, two], [{ ...one }, { ...two }])).toBe(true);
    expect(sameManagers([one, two], [one, { ...two, role: 'RUN_EXECUTOR' }])).toBe(false);
  });
  it('finds the row a refusal names, and knows an answer that does not tell', () => {
    const failure = { kind: 'error' as const, code: 'VALIDATION_FAILED', requestId: null, details: [{ field: 'managers[1]', code: 'NOT_FOUND' }] };
    expect([...refusedRows(failure, 'managers', [row('x'), row('y')])]).toEqual([['y', 'gone']]);
    expect(refusedRows(failure, 'approver_membership_ids', [row('x'), row('y')]).size).toBe(0);
    expect(isUnknown(failure)).toBe(false);
    expect(isUnknown({ ...failure, code: 'NETWORK' })).toBe(true);
  });
});

describe('the attendance reviewer (T-0288)', () => {
  const card = () => within(screen.getByRole('region', { name: 'مراجع الحضور' }));

  it('is one person, named and taken away again, saved apart from the rest', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(card().getByRole('button', { name: 'اختيار مراجع الحضور' }));
    await choose(user, 'بدر');
    await user.click(card().getByRole('button', { name: SAVE }));
    await waitFor(() => expect(api.team.reviewer).toBe(b));
    expect(await card().findByText('حُفظت التغييرات.')).toBeInTheDocument();
    await user.click(card().getByRole('button', { name: /^حذف/ }));
    await user.click(card().getByRole('button', { name: SAVE }));
    await waitFor(() => expect(api.team.reviewer).toBeNull());
  });

  it('who may not name him reads who it is, and that he lost his access', async () => {
    const api = setup();
    Object.assign(api.store, { mayReviewer: false });
    api.team.reviewer = gone;
    await open(api);
    expect(card().getByText('وليد المثالي')).toBeInTheDocument();
    expect(card().getByText(/^لم يعد له دخول إلى النظام/)).toBeInTheDocument();
    expect(card().queryByRole('button')).toBeNull();
  });
});
