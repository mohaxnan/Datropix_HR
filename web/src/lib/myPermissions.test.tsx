import { screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { NavLinks } from '@/app/layout/NavLinks';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { MyPermissionsProvider } from './myPermissions';

const ME = testSession().membership_id;

function effective(codes: string[]) {
  return {
    membership_id: ME,
    items: codes.map((code) => ({ code, scoped: false, scopes: [{ kind: 'ALL', legal_entity_id: null, org_unit_id: null }], via: [] })),
  };
}

function renderNav(answer: () => Response) {
  const { client, requests } = fakeApi({
    'GET /v1/auth/session': () => jsonResponse(200, testSession({ memberships: [{ ...testSession().memberships[0]!, role_codes: ['hr_admin'] }] })),
    [`GET /v1/access/users/${ME}/effective-permissions`]: answer,
  });
  renderScreen(
    <SessionProvider>
      <MyPermissionsProvider>
        <NavLinks currentPath="/" />
      </MyPermissionsProvider>
    </SessionProvider>,
    { client },
  );
  return requests;
}

describe('menu shows a page only to those who may open it (own effective permissions, spec 06 D4)', () => {
  it('hides "roles and permissions" (and other gated admin pages) when the user lacks the read permission', async () => {
    const requests = renderNav(() => jsonResponse(200, effective(['platform.company.read'])));
    await waitFor(() => expect(screen.queryByRole('link', { name: 'الأدوار والصلاحيات' })).not.toBeInTheDocument());
    expect(screen.getByRole('link', { name: 'بيانات الشركة' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'سجل التدقيق' })).not.toBeInTheDocument();
    // Everyone can see his own permissions.
    expect(screen.getByRole('link', { name: 'صلاحياتي' })).toHaveAttribute('href', '/me/access');
    expect(requests.some((request) => request.path === `/v1/access/users/${ME}/effective-permissions`)).toBe(true);
  });

  it('shows it when the user holds platform.role.read', async () => {
    renderNav(() => jsonResponse(200, effective(['platform.role.read'])));
    expect(await screen.findByRole('link', { name: 'الأدوار والصلاحيات' })).toHaveAttribute('href', '/admin/roles');
  });

  it('uses the codes in the session (T-0141, UAT L6): a manager sees his team pages, no admin group, no extra call', async () => {
    const { client, requests } = fakeApi({
      'GET /v1/auth/session': () =>
        jsonResponse(
          200,
          testSession({
            memberships: [{ ...testSession().memberships[0]!, role_codes: ['manager'] }],
            permissions: ['approvals.type.read', 'leave.request.read', 'selfservice.summary.read', 'time.attendance.read'],
          }),
        ),
    });
    renderScreen(
      <SessionProvider>
        <MyPermissionsProvider>
          <NavLinks currentPath="/" />
        </MyPermissionsProvider>
      </SessionProvider>,
      { client },
    );
    expect(await screen.findByRole('link', { name: 'أرصدة الإجازات' })).toHaveAttribute('href', '/leave/balances');
    expect(screen.getByRole('link', { name: 'الحضور اليومي' })).toHaveAttribute('href', '/time/board');
    // Company pages and the whole admin group are gone (an empty group disappears with its label).
    expect(screen.queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'بيانات الشركة' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'مسيرات الرواتب' })).not.toBeInTheDocument();
    expect(screen.queryByText('إدارة الشركة')).not.toBeInTheDocument();
    // Own screens and the inbox need nothing.
    expect(screen.getByRole('link', { name: 'صلاحياتي' })).toBeInTheDocument();
    expect(requests.some((request) => request.path.includes('/effective-permissions'))).toBe(false);
  });

  it('keeps every item when the permissions cannot be read (the server still decides)', async () => {
    renderNav(() => errorResponse(500, 'INTERNAL'));
    expect(await screen.findByRole('link', { name: 'الأدوار والصلاحيات' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'سجل التدقيق' })).toBeInTheDocument();
  });
});
