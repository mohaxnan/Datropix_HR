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
  it('hides gated pages the user may not open; one «الإعدادات» entry for the admin pages (T-0146)', async () => {
    const requests = renderNav(() => jsonResponse(200, effective(['platform.company.read'])));
    await waitFor(() => expect(screen.queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument());
    expect(screen.getByRole('link', { name: 'الإعدادات' })).toHaveAttribute('href', '/admin/settings');
    // The admin pages are reached from the settings hub, not listed one by one.
    expect(screen.queryByRole('link', { name: 'بيانات الشركة' })).not.toBeInTheDocument();
    // Everyone can see his own permissions.
    expect(screen.getByRole('link', { name: 'صلاحياتي' })).toHaveAttribute('href', '/me/access');
    expect(requests.some((request) => request.path === `/v1/access/users/${ME}/effective-permissions`)).toBe(true);
  });

  it('lists the settings entry for a module owner (a change code), not for a plain module read', async () => {
    renderNav(() => jsonResponse(200, effective(['payroll.component.manage'])));
    expect(await screen.findByRole('link', { name: 'الإعدادات' })).toHaveAttribute('href', '/admin/settings');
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
    expect(screen.queryByRole('link', { name: 'الإعدادات' })).not.toBeInTheDocument();
    // Own screens and the inbox need nothing.
    expect(screen.getByRole('link', { name: 'صلاحياتي' })).toBeInTheDocument();
    expect(requests.some((request) => request.path.includes('/effective-permissions'))).toBe(false);
  });

  it('keeps every item when the permissions cannot be read (the server still decides)', async () => {
    renderNav(() => errorResponse(500, 'INTERNAL'));
    expect(await screen.findByRole('link', { name: 'الإعدادات' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'الموظفون' })).toBeInTheDocument();
  });
});
