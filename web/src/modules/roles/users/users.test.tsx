import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type UsersDb, createUsersDb, createUsersHandlers } from '@/mocks/usersHandlers';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { UsersPage } from './UsersPage';

configure({ asyncUtilTimeout: 8_000 });

const ADMIN = grantedPermissions(['platform.user.read', 'platform.role.read', 'platform.role.assign', 'platform.audit.read']);
const VIEWER = grantedPermissions(['platform.user.read', 'platform.role.read']);

const NOURA = 'نورة علي · EMP-0003';
const OWNER = 'عبدالله سالم · EMP-0002';
const MAJED = 'ماجد حسن · EMP-0004';

function renderUsers(db: UsersDb = createUsersDb(), permissions = ADMIN, locale: 'ar' | 'en' = 'ar') {
  const client = createMockApiClient([
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: db.me }))),
    ...createUsersHandlers(db),
  ]);
  const view = renderScreen(
    <SessionProvider>
      <UsersPage />
    </SessionProvider>,
    { client, permissions, locale },
  );
  return { db, ...view };
}

function rowOf(text: string | RegExp): HTMLElement {
  return screen.getByText(text).closest('tr') as HTMLElement;
}

describe('users screen (ux/02 §2, T-0093 part 3)', () => {
  it('lists the company users with roles and status, and the invitations with their state', async () => {
    renderUsers();
    expect(await screen.findByRole('heading', { level: 1, name: 'المستخدمون' })).toBeInTheDocument();
    const users = await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    expect(await within(users).findByText('أنت')).toBeInTheDocument();
    expect(await within(rowOf(OWNER)).findByText('مالك الحساب')).toBeInTheDocument();
    expect(within(rowOf(MAJED)).getByText('موقوف')).toBeInTheDocument();
    // The deactivated user's hint names this company only (never "can't sign in").
    expect(await within(rowOf(MAJED)).findByText(/لا يستطيع الدخول إلى.*شركة تجريبية/)).toBeInTheDocument();

    const invites = await screen.findByRole('table', { name: 'الدعوات' });
    expect(within(invites).getByText('new.hire@example.test').closest('tr')).toHaveTextContent('بانتظار القبول');
    expect(within(invites).getByText('late.reply@example.test').closest('tr')).toHaveTextContent('انتهت الدعوة');
    expect(within(invites).getByText('joined@example.test').closest('tr')).toHaveTextContent('قُبلت');
    // An accepted invitation has nothing left to do.
    expect(
      within(within(invites).getByText('joined@example.test').closest('tr') as HTMLElement).queryByRole('button'),
    ).not.toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });

  it('invites with only the roles the reader may hand out over the whole company, never the owner role', async () => {
    const { user, db } = renderUsers();
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await user.click(screen.getByRole('button', { name: 'دعوة مستخدم' }));
    const dialog = await screen.findByRole('dialog', { name: 'دعوة مستخدم' });
    expect(await within(dialog).findByRole('checkbox', { name: 'موظف' })).toBeInTheDocument();
    // Payroll maker grants a permission the reader does not hold → not offered (grant ≤ own).
    await waitFor(() => expect(within(dialog).queryByRole('checkbox', { name: 'معدّ الرواتب' })).not.toBeInTheDocument());
    expect(within(dialog).queryByRole('checkbox', { name: 'مالك الحساب' })).not.toBeInTheDocument();
    expect(within(dialog).getByRole('checkbox', { name: 'أخصائي الموارد البشرية' })).toBeInTheDocument();
    expect(within(dialog).getByText(/لا تظهر هنا الأدوار التي تمنح صلاحيات لا تملكها/)).toBeInTheDocument();

    // Checked before sending: nothing reaches the server.
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الدعوة' }));
    expect(within(dialog).getByText('أدخل البريد الإلكتروني.')).toBeInTheDocument();
    expect(within(dialog).getByText('اختر دوراً واحداً على الأقل.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/البريد الإلكتروني/), 'not-an-address');
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الدعوة' }));
    expect(within(dialog).getByText(/البريد الإلكتروني غير صحيح/)).toBeInTheDocument();
    expect(db.invites).toHaveLength(3);

    await user.clear(within(dialog).getByLabelText(/البريد الإلكتروني/));
    await user.type(within(dialog).getByLabelText(/البريد الإلكتروني/), '  New.Person@Example.TEST ');
    await user.click(within(dialog).getByRole('checkbox', { name: 'موظف' }));
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الدعوة' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(await screen.findByText(/أُرسلت الدعوة إلى/)).toBeInTheDocument();
    expect(db.invites[0]).toMatchObject({ email: 'new.person@example.test', role_codes: ['employee'] });
    const invites = screen.getByRole('table', { name: 'الدعوات' });
    expect(within(invites).getByText('new.person@example.test').closest('tr')).toHaveTextContent('بانتظار القبول');
  });

  it('says plainly when the sign-in service is down (503): nothing is sent or saved', async () => {
    const { user, db } = renderUsers(createUsersDb({ identityDown: true }));
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await user.click(screen.getByRole('button', { name: 'دعوة مستخدم' }));
    const dialog = await screen.findByRole('dialog', { name: 'دعوة مستخدم' });
    await user.type(within(dialog).getByLabelText(/البريد الإلكتروني/), 'someone@example.test');
    await user.click(await within(dialog).findByRole('checkbox', { name: 'موظف' }));
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الدعوة' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('خدمة الدخول غير متاحة الآن، فلم تُرسل الدعوة ولم يُحفظ شيء.');
    expect(db.invites).toHaveLength(3);
  });

  it('a 403 (grant ≤ own) gets its own sentence', async () => {
    const { user, db } = renderUsers();
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await user.click(screen.getByRole('button', { name: 'دعوة مستخدم' }));
    const dialog = await screen.findByRole('dialog', { name: 'دعوة مستخدم' });
    await waitFor(() => expect(within(dialog).queryByRole('checkbox', { name: 'معدّ الرواتب' })).not.toBeInTheDocument());
    // The reader lost a permission after the page loaded: the server refuses the role.
    db.myCodes!.delete('people.employee.read');
    await user.type(within(dialog).getByLabelText(/البريد الإلكتروني/), 'someone@example.test');
    await user.click(within(dialog).getByRole('checkbox', { name: 'أخصائي الموارد البشرية' }));
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الدعوة' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/لا تملك الصلاحية لهذا الإجراء/);
  });

  it('resends an open invitation (new link, the old one revoked) and revokes an expired one', async () => {
    const { user, db } = renderUsers();
    const invites = await screen.findByRole('table', { name: 'الدعوات' });
    await user.click(within(invites).getByRole('button', { name: /إجراءات الدعوة إلى.*new\.hire@example\.test/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إعادة إرسال الدعوة' }));
    const resend = await screen.findByRole('dialog', { name: 'إعادة إرسال الدعوة' });
    expect(within(resend).getByText('new.hire@example.test')).toBeInTheDocument();
    await user.click(within(resend).getByRole('button', { name: 'إعادة الإرسال' }));
    expect(await screen.findByText(/أُعيد إرسال الدعوة إلى/)).toBeInTheDocument();
    expect(db.invites.filter((invite) => invite.email === 'new.hire@example.test')).toHaveLength(2);
    expect(db.invites.find((invite) => invite.id === '0e960000-0000-4000-8000-000000000001')?.revoked_at).not.toBeNull();
    const rows = within(screen.getByRole('table', { name: 'الدعوات' }))
      .getAllByText('new.hire@example.test')
      .map((cell) => cell.closest('tr')?.textContent ?? '');
    expect(rows.some((text) => text.includes('بانتظار القبول'))).toBe(true);
    expect(rows.some((text) => text.includes('أُلغيت'))).toBe(true);

    await user.click(within(screen.getByRole('table', { name: 'الدعوات' })).getByRole('button', { name: /late\.reply@example\.test/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدعوة' }));
    const revoke = await screen.findByRole('dialog', { name: 'إلغاء الدعوة' });
    await user.click(within(revoke).getByRole('button', { name: 'إلغاء الدعوة' }));
    expect(await screen.findByText(/أُلغيت الدعوة إلى/)).toBeInTheDocument();
    expect(db.invites.find((invite) => invite.email === 'late.reply@example.test')?.revoked_at).not.toBeNull();
  });

  it('a resend of an invitation accepted meanwhile is refused with a clear sentence (409)', async () => {
    const { user, db } = renderUsers();
    const invites = await screen.findByRole('table', { name: 'الدعوات' });
    await user.click(within(invites).getByRole('button', { name: /new\.hire@example\.test/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إعادة إرسال الدعوة' }));
    const dialog = await screen.findByRole('dialog', { name: 'إعادة إرسال الدعوة' });
    db.invites[0]!.accepted_at = '2026-12-26T08:00:00Z';
    await user.click(within(dialog).getByRole('button', { name: 'إعادة الإرسال' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/قُبلت هذه الدعوة من قبل/);
  });

  it('deactivates and reactivates a member after a named confirmation; never offered on one\'s own row', async () => {
    const { user, db } = renderUsers();
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await user.click(screen.getByRole('button', { name: `إجراءات ${NOURA}` }));
    await user.click(await screen.findByRole('menuitem', { name: 'إيقاف المستخدم' }));
    const dialog = await screen.findByRole('dialog', { name: /إيقاف.*نورة علي/ });
    expect(await within(dialog).findByText(/ينتهي وصوله إلى.*شركة تجريبية.*فوراً/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'إيقاف المستخدم' }));
    expect(await screen.findByText(/أُوقف/)).toBeInTheDocument();
    await waitFor(() => expect(within(rowOf(NOURA)).getByText('موقوف')).toBeInTheDocument());
    expect(db.members.find((member) => member.employee?.employee_code === 'EMP-0003')?.status).toBe('SUSPENDED');

    await user.click(screen.getByRole('button', { name: `إجراءات ${MAJED}` }));
    await user.click(await screen.findByRole('menuitem', { name: 'إعادة تفعيل' }));
    const back = await screen.findByRole('dialog', { name: /إعادة تفعيل.*ماجد حسن/ });
    await user.click(within(back).getByRole('button', { name: 'إعادة التفعيل' }));
    await waitFor(() => expect(within(rowOf(MAJED)).getByText('نشط')).toBeInTheDocument());

    // Own row: only the permissions link.
    await user.click(screen.getByRole('button', { name: 'إجراءات أنت' }));
    expect(await screen.findByRole('menuitem', { name: 'صلاحيات المستخدم' })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: 'إيقاف المستخدم' })).not.toBeInTheDocument();
  });

  it('an HR admin cannot switch off an owner (403), and the last active owner stays (409 LAST_OWNER)', async () => {
    const first = renderUsers();
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await first.user.click(screen.getByRole('button', { name: `إجراءات ${OWNER}` }));
    await first.user.click(await screen.findByRole('menuitem', { name: 'إيقاف المستخدم' }));
    let dialog = await screen.findByRole('dialog', { name: /إيقاف/ });
    await first.user.click(within(dialog).getByRole('button', { name: 'إيقاف المستخدم' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/لا تملك الصلاحية لهذا الإجراء/);
    first.unmount();

    const second = renderUsers(createUsersDb({ meIsOwner: true }));
    await screen.findByRole('table', { name: 'مستخدمو الشركة' });
    await second.user.click(screen.getByRole('button', { name: `إجراءات ${OWNER}` }));
    await second.user.click(await screen.findByRole('menuitem', { name: 'إيقاف المستخدم' }));
    dialog = await screen.findByRole('dialog', { name: /إيقاف/ });
    await second.user.click(within(dialog).getByRole('button', { name: 'إيقاف المستخدم' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/لا يمكن إيقاف آخر مالك نشط للحساب/);
    expect(second.db.members.find((member) => member.employee?.employee_code === 'EMP-0002')?.status).toBe('ACTIVE');
  });

  it('a reader without «assign roles» sees the lists but no invite, resend, revoke or deactivate', async () => {
    renderUsers(createUsersDb(), VIEWER);
    await screen.findByRole('table', { name: 'الدعوات' });
    expect(screen.getByText(/فهذه الصفحة للاطلاع فقط/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'دعوة مستخدم' })).not.toBeInTheDocument();
    expect(within(screen.getByRole('table', { name: 'الدعوات' })).queryByRole('button')).not.toBeInTheDocument();
  });

  it('without «view users» the page is denied (no list, no counts)', async () => {
    renderUsers(createUsersDb({ reader: { userRead: false, assign: false } }), grantedPermissions([]));
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('only me in the company → the empty state invites colleagues; no invitations yet → its own empty line', async () => {
    const db = createUsersDb();
    db.members = db.members.slice(0, 1);
    db.invites = [];
    renderUsers(db);
    expect(await screen.findByText('أنت المستخدم الوحيد حالياً. ادعُ زملاءك ليعملوا معك.')).toBeInTheDocument();
    expect(await screen.findByText('لم تُرسل أي دعوة بعد.')).toBeInTheDocument();
  });

  it('renders in English, left to right', async () => {
    renderUsers(createUsersDb(), ADMIN, 'en');
    expect(await screen.findByRole('heading', { level: 1, name: 'Users' })).toBeInTheDocument();
    const invites = await screen.findByRole('table', { name: 'Invitations' });
    expect(within(invites).getByText('late.reply@example.test').closest('tr')).toHaveTextContent('Invitation expired');
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
  });
});
