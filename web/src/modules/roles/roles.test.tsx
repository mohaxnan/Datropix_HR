import { configure, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { grantedPermissions } from '@/lib/permissions';
import { page } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { ComparePage } from './ComparePage';
import { LookupPage } from './LookupPage';
import { RolePage } from './RolePage';
import { RolesPage } from './RolesPage';
import { UserAccessPage } from './UserAccessPage';
import { perm, roleView } from './rolesFixtures';

configure({ asyncUtilTimeout: 8_000 });

const MEMBER = '0193a000-0000-7000-8000-0000000000a1';
const ENTITY = '0193a000-0000-7000-8000-0000000000e1';

const CATALOG = [
  perm('people.employee.read'),
  perm('time.attendance.read', { scoped: true }),
  perm('time.punch.manage', { scoped: true, requires: ['time.attendance.read'] }),
  perm('leave.request.submit'),
  perm('payroll.run.lock', { sensitive: true }),
  perm('platform.settings.read'),
];

const SUPERVISOR = roleView({
  code: 'c_ab12cd34',
  user_count: 2,
  grants: [
    { code: 'people.employee.read', reach: 'ASSIGNED' },
    { code: 'time.attendance.read', reach: 'ASSIGNED' },
  ],
});
const OWNER = roleView({ code: 'owner', name_ar: 'مالك الحساب', name_en: 'Account owner', is_system: true, user_count: 1 });
const HR = roleView({
  code: 'hr_admin',
  name_ar: 'مدير الموارد البشرية',
  name_en: 'HR admin',
  is_system: true,
  customized: true,
  user_count: 4,
  new_codes: ['payroll.run.lock'],
  grants: [{ code: 'time.attendance.read', reach: 'TEAM' }],
});

function member(id: string, roles: Array<Partial<Schemas['RoleAssignment']>>): Schemas['Member'] {
  return {
    membership_id: id,
    user_id: '0193a000-0000-7000-8000-0000000000f1',
    status: 'ACTIVE',
    created_at: '2026-11-01T08:00:00Z',
    employee: null,
    roles: roles.map((role) => ({
      id: '0193a000-0000-7000-8000-0000000000c1',
      membership_id: id,
      role_code: 'c_ab12cd34',
      scope: 'LEGAL_ENTITY',
      legal_entity_id: ENTITY,
      org_unit_id: null,
      created_at: '2026-12-05T08:00:00Z',
      ...role,
    })),
  };
}

const ENTITIES = page([{ id: ENTITY, name_ar: 'فرع جدة', name_en: 'Jeddah branch' }]);

function baseRoutes(overrides: Parameters<typeof fakeApi>[0] = {}): Parameters<typeof fakeApi>[0] {
  return {
    'GET /v1/access/permissions': () => jsonResponse(200, { permissions: CATALOG }),
    'GET /v1/access/roles': () => jsonResponse(200, { roles: [OWNER, HR, SUPERVISOR] }),
    'GET /v1/access/roles/c_ab12cd34': () => jsonResponse(200, SUPERVISOR),
    'GET /v1/access/roles/owner': () => jsonResponse(200, OWNER),
    'GET /v1/access/roles/hr_admin': () => jsonResponse(200, HR),
    'GET /v1/access/users': () => jsonResponse(200, page([member(MEMBER, [{}])])),
    'GET /v1/tenancy/legal-entities': () => jsonResponse(200, ENTITIES),
    'GET /v1/people/org-units': () => jsonResponse(200, { items: [] }),
    ...overrides,
  };
}

const MANAGER = grantedPermissions([
  'platform.role.read',
  'platform.role.manage',
  'platform.role.assign',
  'platform.user.read',
  'platform.audit.read',
]);

describe('roles list (spec 06 §1)', () => {
  it('lists default roles first with type, changed badge, users and coverage; banner for new codes', async () => {
    const { client } = fakeApi(baseRoutes());
    renderScreen(<RolesPage />, { client, permissions: MANAGER });
    const items = await screen.findAllByRole('listitem');
    const names = screen.getAllByRole('link', { name: /مالك الحساب|مدير الموارد البشرية|مشرف الفرع/ }).map((link) => link.textContent);
    expect(names).toEqual(['مالك الحساب', 'مدير الموارد البشرية', 'مشرف الفرع']);
    expect(items.length).toBeGreaterThan(2);
    expect(screen.getByText('معدَّل')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '4 مستخدمين' })).toHaveAttribute('href', '/admin/roles/hr_admin?tab=users');
    expect(screen.getAllByText('الحضور والدوام: 1 من 2').length).toBeGreaterThan(0);
    expect(screen.getByText('أضيفت صلاحية جديدة للنظام ولم تُراجَع في الأدوار المعدَّلة.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'مراجعة' })).toHaveAttribute('href', '/admin/roles/hr_admin?view=new');
    expect(screen.getByRole('button', { name: 'دور جديد' })).toBeInTheDocument();
  });

  it('search by a permission label shows what matched', async () => {
    const { client } = fakeApi(baseRoutes());
    const { user } = renderScreen(<RolesPage />, { client, permissions: MANAGER });
    await screen.findByRole('link', { name: 'مشرف الفرع' });
    await user.type(screen.getByLabelText('ابحث باسم الدور أو صلاحية'), 'عرض ملفات الموظفين');
    expect(screen.getByText('يتضمّن: عرض ملفات الموظفين والهيكل التنظيمي')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'مالك الحساب' })).not.toBeInTheDocument();
    await user.clear(screen.getByLabelText('ابحث باسم الدور أو صلاحية'));
    await user.type(screen.getByLabelText('ابحث باسم الدور أو صلاحية'), 'zzz');
    expect(screen.getByText('لا يوجد دور أو صلاحية بهذا الاسم.')).toBeInTheDocument();
  });

  it('without platform.role.manage there is no "new role"; a 403 shows the denied state', async () => {
    const { client } = fakeApi(baseRoutes());
    renderScreen(<RolesPage />, { client, permissions: grantedPermissions(['platform.role.read']) });
    await screen.findByRole('link', { name: 'مشرف الفرع' });
    expect(screen.queryByRole('button', { name: 'دور جديد' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'من يملك صلاحية…؟' })).not.toBeInTheDocument();

    const denied = fakeApi(baseRoutes({ 'GET /v1/access/roles': () => errorResponse(403, 'FORBIDDEN') }));
    renderScreen(<RolesPage />, { client: denied.client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByText(/permission/i)).toBeInTheDocument();
  });

  it('creates a role from a template and opens it', async () => {
    const { client, requests } = fakeApi(
      baseRoutes({ 'POST /v1/access/roles': () => jsonResponse(201, roleView({ code: 'c_newrole1' })) }),
    );
    const { user } = renderScreen(<RolesPage />, { client, permissions: MANAGER, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New role' }));
    const dialog = await screen.findByRole('dialog', { name: 'New role' });
    await user.click(within(dialog).getByRole('button', { name: 'Create and continue' }));
    expect(within(dialog).getByText('Check the marked fields.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Role name in Arabic/), 'مدقق');
    await user.type(within(dialog).getByLabelText(/Role name in English/), 'Auditor');
    await user.click(within(dialog).getByRole('radio', { name: 'Starter template' }));
    await user.selectOptions(within(dialog).getByLabelText(/^Template/), 'READ_ONLY');
    await user.click(within(dialog).getByRole('button', { name: 'Create and continue' }));
    await waitFor(() => expect(window.location.pathname).toBe('/admin/roles/c_newrole1'));
    const post = requests.find((request) => request.method === 'POST')!;
    expect(post.body).toEqual({
      name_ar: 'مدقق',
      name_en: 'Auditor',
      description_ar: null,
      description_en: null,
      copy_from_role_code: null,
      template: 'READ_ONLY',
    });
  });

  it('a taken name is shown on the field', async () => {
    const { client } = fakeApi(
      baseRoutes({ 'POST /v1/access/roles': () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'name_ar', code: 'TAKEN' }]) }),
    );
    const { user } = renderScreen(<RolesPage />, { client, permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'دور جديد' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/اسم الدور بالعربية/), 'مشرف الفرع');
    await user.type(within(dialog).getByLabelText(/اسم الدور بالإنجليزية/), 'Branch supervisor');
    await user.click(within(dialog).getByRole('button', { name: 'إنشاء ومتابعة' }));
    expect(await within(dialog).findAllByText('يوجد دور بهذا الاسم. اختر اسماً آخر.')).not.toHaveLength(0);
    expect(within(dialog).getByLabelText(/اسم الدور بالعربية/)).toHaveAttribute('aria-invalid', 'true');
  });
});

describe('role page: permission tree (spec 06 §2.1)', () => {
  it('offers a reach select only where the server accepts one and says so plainly elsewhere', async () => {
    const { client } = fakeApi(baseRoutes());
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER });
    expect(await screen.findByRole('heading', { level: 1, name: 'مشرف الفرع' })).toBeInTheDocument();
    // Groups with a grant are open; people.employee.read is about people but not narrowable yet.
    expect(screen.getByText('حسب التعيين — لا يمكن تضييقه بعد')).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'المدى: عرض ملفات الموظفين والهيكل التنظيمي' })).not.toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'المدى: عرض الدوامات والبصمات والحضور والتصحيحات' })).toHaveValue('ASSIGNED');
    // Closed groups open on demand.
    await user.click(screen.getByRole('button', { name: 'توسيع الكل' }));
    expect(screen.getByText('لنفسه فقط')).toBeInTheDocument();
    expect(screen.getAllByText('على مستوى الشركة').length).toBeGreaterThan(0);
  });

  it('says what no role holding the leave window right means (T-0254 S1, d700-3)', async () => {
    const { client } = fakeApi(
      baseRoutes({
        'GET /v1/access/permissions': () => jsonResponse(200, { permissions: [...CATALOG, perm('leave.request.outside_window', { scoped: true })] }),
      }),
    );
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER });
    expect(await screen.findByRole('heading', { level: 1, name: 'مشرف الفرع' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'توسيع الكل' }));
    expect(screen.getByText('طلب إجازة نيابةً عن موظف بتاريخ بداية خارج المدة المسموحة، مع ذكر السبب')).toBeInTheDocument();
    const note = screen.getByText(/^بدونها لا يستطيع أحد تسجيل إجازة يقع تاريخ بدايتها خارج المدة/);
    expect(note).toBeInTheDocument();
    // u708-7: the note is read with the box it is about, and with no other.
    const box = screen.getByRole('checkbox', { name: /^طلب إجازة نيابةً عن موظف بتاريخ بداية خارج المدة المسموحة، مع ذكر السبب/ });
    expect(box).toHaveAccessibleDescription(note.textContent!);
    expect(screen.getAllByRole('checkbox').filter((other) => other.hasAttribute('aria-describedby'))).toEqual([box]);
    // Only that permission carries a note.
    expect(screen.getAllByText(/^بدونها/)).toHaveLength(1);
  });

  it('saves through the review dialog with the version read; shows each server refusal in words', async () => {
    let attempt = 0;
    const { client, requests } = fakeApi(
      baseRoutes({
        'PUT /v1/access/roles/c_ab12cd34/grants': () => {
          attempt += 1;
          if (attempt === 1) {
            return errorResponse(403, 'FORBIDDEN', [{ field: 'payroll.run.lock', code: 'NOT_HELD' }]);
          }
          return jsonResponse(200, {
            role: roleView({ ...SUPERVISOR, version: 4, grants: [...SUPERVISOR.grants, { code: 'payroll.run.lock', reach: 'ASSIGNED' }] }),
            added: [{ code: 'payroll.run.lock', reach: 'ASSIGNED' }],
            removed: [],
            reach_changed: [],
          });
        },
      }),
    );
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER });
    await screen.findByRole('heading', { level: 1, name: 'مشرف الفرع' });
    await user.click(screen.getByRole('button', { name: 'توسيع الكل' }));
    await user.click(screen.getByRole('checkbox', { name: /اعتماد مسير الرواتب نهائياً/ }));
    expect(screen.getByText(/تتيح هذه الصلاحية الوصول لبيانات مالية/)).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'المدى: عرض الدوامات والبصمات والحضور والتصحيحات' }), 'TEAM');
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));

    const dialog = await screen.findByRole('dialog', { name: 'مراجعة التغييرات على «مشرف الفرع»' });
    expect(within(dialog).getByText('سيتأثر مستخدمان بهذا التغيير.')).toBeInTheDocument();
    expect(within(dialog).getByText(/منح: اعتماد مسير الرواتب نهائياً \(قفل\) \(حسب التعيين\)/)).toBeInTheDocument();
    expect(within(dialog).getByText('تغيير المدى: عرض الدوامات والبصمات والحضور والتصحيحات من «حسب التعيين» إلى «فريقه»')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/سبب التغيير/), 'طلب الإدارة');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ وتطبيق على مستخدمَين' }));
    expect(await within(dialog).findByText(/لا يمكنك منح صلاحية أو مدى لا تملكه أنت على كل الشركة: اعتماد مسير الرواتب/)).toBeInTheDocument();

    const put = requests.find((request) => request.method === 'PUT')!;
    expect(put.body).toEqual({
      expected_version: 3,
      reason: 'طلب الإدارة',
      grants: [
        { code: 'payroll.run.lock', reach: 'ASSIGNED' },
        { code: 'people.employee.read', reach: 'ASSIGNED' },
        { code: 'time.attendance.read', reach: 'TEAM' },
      ],
    });
    await user.click(within(dialog).getByRole('button', { name: 'حفظ وتطبيق على مستخدمَين' }));
    expect(await screen.findByText('حُفظت صلاحيات الدور، وتسري على مستخدميه من طلبهم التالي.')).toBeInTheDocument();
  });

  it('a stale version offers a refresh that drops the draft', async () => {
    const { client, requests } = fakeApi(
      baseRoutes({
        'PUT /v1/access/roles/c_ab12cd34/grants': () =>
          errorResponse(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]),
      }),
    );
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER, locale: 'en' });
    await screen.findByRole('heading', { level: 1, name: 'Branch supervisor' });
    await user.click(screen.getByRole('checkbox', { name: /View employee files/ }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Save and apply to 2 users' }));
    expect(await within(dialog).findByText(/Someone else changed this role just now/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Refresh the page' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(screen.queryByRole('button', { name: 'Save changes' })).not.toBeInTheDocument();
    expect(requests.filter((request) => request.path === '/v1/access/roles/c_ab12cd34' && request.method === 'GET')).toHaveLength(2);
  });

  it('owner role and users without manage get a read-only tree', async () => {
    const { client } = fakeApi(baseRoutes());
    const first = renderScreen(<RolePage code="owner" />, { client, permissions: MANAGER });
    expect(await screen.findByText('يملك مالك الحساب كل الصلاحيات دائماً، ولا يمكن تعديلها.')).toBeInTheDocument();
    for (const box of screen.queryAllByRole('checkbox')) expect(box).toBeDisabled();
    first.unmount();

    const other = fakeApi(baseRoutes());
    renderScreen(<RolePage code="c_ab12cd34" />, { client: other.client, permissions: grantedPermissions(['platform.role.read']) });
    expect(await screen.findByText('لا تملك صلاحية تعديل الأدوار، فهذه الصفحة للاطلاع فقط.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'منح كل صلاحيات «الحضور والدوام»' })).not.toBeInTheDocument();
    // No audit permission → no history tab (not a denied tab).
    expect(screen.queryByRole('tab', { name: 'السجل' })).not.toBeInTheDocument();
  });

  it('users tab: who holds it, at which reach; assign with a dry-run preview', async () => {
    const OTHER = '0193a000-0000-7000-8000-0000000000a2';
    const { client, requests } = fakeApi(
      baseRoutes({
        'GET /v1/access/users': () => jsonResponse(200, page([member(MEMBER, [{}]), member(OTHER, [])])),
        [`POST /v1/access/users/${OTHER}/roles/preview`]: () =>
          jsonResponse(200, { counts: [{ code: 'people.employee.read', people: null }, { code: 'time.attendance.read', people: 37 }] }),
        [`POST /v1/access/users/${OTHER}/roles`]: () =>
          jsonResponse(201, member(OTHER, [{ scope: 'ALL', legal_entity_id: null }]).roles[0]),
      }),
    );
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER, locale: 'en' });
    await screen.findByRole('heading', { level: 1, name: 'Branch supervisor' });
    await user.click(screen.getByRole('tab', { name: 'Users' }));
    const table = await screen.findByRole('table', { name: 'Users of the role' });
    expect(within(table).getByText('Legal entity — Jeddah branch')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Assign a user' }));
    const dialog = await screen.findByRole('dialog', { name: 'Assign "Branch supervisor" to a user' });
    await user.selectOptions(within(dialog).getByLabelText(/^User/), OTHER);
    await user.click(within(dialog).getByRole('radio', { name: 'Whole company' }));
    expect(await within(dialog).findByText('View shifts, punches, attendance and corrections — employees: 37')).toBeInTheDocument();
    expect(within(dialog).getByText('View employee files and the org structure — company-wide')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Assign' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const post = requests.find((request) => request.method === 'POST' && request.path === `/v1/access/users/${OTHER}/roles`)!;
    expect(post.body).toEqual({ role_code: 'c_ab12cd34', scope: 'ALL', legal_entity_id: null, org_unit_id: null });
  });

  it('history tab: events of this role with before/after as review lines', async () => {
    const { client, requests } = fakeApi(
      baseRoutes({
        'GET /v1/audit/events': () =>
          jsonResponse(
            200,
            page([
              {
                id: '0193a000-0000-7000-8000-0000000000d1',
                occurred_at: '2026-12-10T09:00:00Z',
                actor_kind: 'USER',
                actor_user_id: '0193a000-0000-7000-8000-0000000000f1',
                action: 'access.role.grants_update',
                entity_type: 'role',
                entity_id: SUPERVISOR.id,
                before: { grants: [{ code: 'time.attendance.read', reach: 'ASSIGNED' }] } as never,
                after: { grants: [{ code: 'time.attendance.read', reach: 'TEAM' }], reason: 'تقليص' } as never,
                has_encrypted_values: false,
                request_id: null,
                ip: null,
              },
            ]),
          ),
      }),
    );
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER });
    await screen.findByRole('heading', { level: 1, name: 'مشرف الفرع' });
    await user.click(screen.getByRole('tab', { name: 'السجل' }));
    const table = await screen.findByRole('table', { name: 'سجل تغييرات الدور' });
    expect(within(table).getByText('تعديل صلاحيات دور')).toBeInTheDocument();
    expect(within(table).getByText('تقليص')).toBeInTheDocument();
    await user.click(within(table).getByRole('button', { name: 'تفاصيل: تعديل صلاحيات دور' }));
    expect(within(table).getByText(/تغيير المدى: عرض الدوامات .* من «حسب التعيين» إلى «فريقه»/)).toBeInTheDocument();
    const log = requests.find((request) => request.path === '/v1/audit/events')!;
    expect(log.query.get('entity_type')).toBe('role');
    expect(log.query.get('entity_id')).toBe(SUPERVISOR.id);
  });

  it('delete: blocked with the user count while in use', async () => {
    const { client } = fakeApi(baseRoutes());
    const { user } = renderScreen(<RolePage code="c_ab12cd34" />, { client, permissions: MANAGER });
    await screen.findByRole('heading', { level: 1, name: 'مشرف الفرع' });
    await user.click(screen.getByRole('button', { name: 'إجراءات أخرى' }));
    await user.click(await screen.findByRole('menuitem', { name: 'حذف الدور' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('لا يمكن حذف الدور لأنه معيّن لـ مستخدمان. أزله منهم أولاً.')).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'حذف الدور نهائياً' })).not.toBeInTheDocument();
  });
});

describe('user access page (spec 06 §4)', () => {
  const EFFECTIVE = {
    membership_id: MEMBER,
    items: [
      {
        code: 'time.attendance.read',
        scoped: true,
        scopes: [{ kind: 'TEAM_IN_LEGAL_ENTITY', legal_entity_id: ENTITY, org_unit_id: null }],
        via: [
          {
            role_code: 'c_ab12cd34',
            grant_reach: 'TEAM',
            assignment_scope: 'LEGAL_ENTITY',
            legal_entity_id: ENTITY,
            org_unit_id: null,
            effective: { kind: 'TEAM_IN_LEGAL_ENTITY', legal_entity_id: ENTITY, org_unit_id: null },
          },
          {
            role_code: 'hr_admin',
            grant_reach: 'TEAM',
            assignment_scope: 'SELF',
            legal_entity_id: null,
            org_unit_id: null,
            effective: null,
          },
        ],
      },
      {
        code: 'platform.settings.read',
        scoped: false,
        scopes: [{ kind: 'ALL', legal_entity_id: null, org_unit_id: null }],
        via: [],
      },
    ],
  } satisfies Schemas['EffectivePermissionList'];

  it('shows roles, the server-computed reach and why (both roles named)', async () => {
    const { client } = fakeApi(
      baseRoutes({ [`GET /v1/access/users/${MEMBER}/effective-permissions`]: () => jsonResponse(200, EFFECTIVE) }),
    );
    const { user } = renderScreen(<UserAccessPage membershipId={MEMBER} />, { client, permissions: MANAGER });
    expect(await screen.findByRole('heading', { level: 2, name: 'الأدوار' })).toBeInTheDocument();
    expect(screen.getByText('المدى: كيان نظامي — فرع جدة')).toBeInTheDocument();
    expect(screen.getByText('فريقه في فرع جدة')).toBeInTheDocument();
    expect(screen.getByText('على مستوى الشركة')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'لماذا يملك «عرض الدوامات والبصمات والحضور والتصحيحات»؟' }));
    expect(screen.getByText('من دور «مشرف الفرع»: مدى الصلاحية «فريقه» × تعيين «كيان نظامي — فرع جدة»')).toBeInTheDocument();
    expect(screen.getByText(/من دور «مدير الموارد البشرية»: .* لا تقاطع/)).toBeInTheDocument();
  });

  it('a 403 shows the denied state with the permissions needed', async () => {
    const { client } = fakeApi(
      baseRoutes({ [`GET /v1/access/users/${MEMBER}/effective-permissions`]: () => errorResponse(403, 'FORBIDDEN') }),
    );
    renderScreen(<UserAccessPage membershipId={MEMBER} />, { client, permissions: MANAGER });
    expect(await screen.findByText(/تحتاج صلاحيتي «عرض المستخدمين وأدوارهم»/)).toBeInTheDocument();
  });

  it('self view is read-only (no add / change / remove)', async () => {
    const { client } = fakeApi(
      baseRoutes({ [`GET /v1/access/users/${MEMBER}/effective-permissions`]: () => jsonResponse(200, EFFECTIVE) }),
    );
    renderScreen(<UserAccessPage membershipId={MEMBER} self />, { client, permissions: MANAGER });
    expect(await screen.findByRole('heading', { level: 1, name: 'صلاحياتي' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إضافة دور' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /إجراءات/ })).not.toBeInTheDocument();
  });
});

describe('who can… (spec 06 §6) and compare (§2.5)', () => {
  it('lists the holders of a permission with role and effective reach; exports CSV', async () => {
    const { client, requests } = fakeApi(
      baseRoutes({
        'GET /v1/people/employees': () => jsonResponse(200, page([])),
        'GET /v1/access/permissions/payroll.run.lock/holders': () =>
          jsonResponse(200, {
            code: 'payroll.run.lock',
            items: [
              {
                membership_id: MEMBER,
                user_id: '0193a000-0000-7000-8000-0000000000f1',
                scopes: [{ kind: 'ALL', legal_entity_id: null, org_unit_id: null }],
                via: [
                  {
                    role_code: 'hr_admin',
                    grant_reach: 'ASSIGNED',
                    assignment_scope: 'ALL',
                    legal_entity_id: null,
                    org_unit_id: null,
                    effective: { kind: 'ALL', legal_entity_id: null, org_unit_id: null },
                  },
                ],
              },
            ],
          }),
        'GET /v1/access/permissions/payroll.run.lock/holders/export': () =>
          jsonResponse(200, { file_name: 'holders.csv', content_type: 'text/csv', content: 'membership_id\r\n' }),
      }),
    );
    URL.createObjectURL = () => 'blob:x';
    URL.revokeObjectURL = () => undefined;
    const { user } = renderScreen(<LookupPage />, { client, permissions: MANAGER });
    await user.selectOptions(await screen.findByLabelText(/^اختر صلاحية/), 'payroll.run.lock');
    await user.click(screen.getByRole('button', { name: 'عرض' }));
    const table = await screen.findByRole('table', { name: 'من يملك الصلاحية' });
    expect(within(table).getByText('مدير الموارد البشرية (حسب التعيين)')).toBeInTheDocument();
    expect(within(table).getByText('كل الموظفين')).toBeInTheDocument();
    expect(screen.getByText(/مستخدم واحد يملكها/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تصدير CSV' }));
    expect(await screen.findByText('نُزّل الملف.')).toBeInTheDocument();
    expect(requests.some((request) => request.path.endsWith('/holders/export'))).toBe(true);
  });

  it('compares two roles, only the rows that differ', async () => {
    window.history.replaceState(null, '', '/admin/roles/compare?a=hr_admin&b=c_ab12cd34');
    const { client } = fakeApi(baseRoutes());
    renderScreen(<ComparePage />, { client, permissions: MANAGER, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Permissions of the two roles' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(3); // header + people.employee.read + time.attendance.read
    expect(within(table).getByRole('rowheader', { name: /View shifts/ })).toBeInTheDocument();
    expect(within(table).getByText('Own team')).toBeInTheDocument();
    window.history.replaceState(null, '', '/');
  });
});

