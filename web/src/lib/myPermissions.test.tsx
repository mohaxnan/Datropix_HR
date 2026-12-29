import { act, cleanup, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { NavLinks } from '@/app/layout/NavLinks';
import { SectionTabs } from '@/app/layout/SectionTabs';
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

/** The menu, and the tabs of the section of `path`: together they list what the reader may open. */
function renderNav(answer: () => Response, path = '/') {
  const { client, requests } = fakeApi({
    'GET /v1/auth/session': () => jsonResponse(200, testSession({ memberships: [{ ...testSession().memberships[0]!, role_codes: ['hr_admin'] }] })),
    [`GET /v1/access/users/${ME}/effective-permissions`]: answer,
  });
  renderScreen(
    <SessionProvider>
      <MyPermissionsProvider>
        <NavLinks currentPath={path} />
        <SectionTabs currentPath={path} />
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
    // Everyone has his own pages, his permissions among them.
    expect(screen.getByRole('link', { name: 'خدماتي' })).toHaveAttribute('href', '/me');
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
          <NavLinks currentPath="/time/board" />
          <SectionTabs currentPath="/time/board" />
        </MyPermissionsProvider>
      </SessionProvider>,
      { client },
    );
    // In the menu and as a tab.
    for (const link of await screen.findAllByRole('link', { name: 'أرصدة الإجازات' })) expect(link).toHaveAttribute('href', '/leave/balances');
    for (const link of screen.getAllByRole('link', { name: 'الحضور اليومي' })) expect(link).toHaveAttribute('href', '/time/board');
    expect(screen.queryByRole('link', { name: 'البصمات' })).not.toBeInTheDocument();
    // Company pages and the whole admin group are gone (an empty group disappears with its label).
    expect(screen.queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'بيانات الشركة' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'مسير الرواتب' })).not.toBeInTheDocument();
    expect(screen.queryByText('إدارة الشركة')).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'الإعدادات' })).not.toBeInTheDocument();
    // Own screens and requests need nothing.
    expect(screen.getByRole('link', { name: 'خدماتي' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'الطلبات' })).toHaveAttribute('href', '/requests');
    expect(requests.some((request) => request.path.includes('/effective-permissions'))).toBe(false);
  });

  it('lists «كل الطلبات» for who may read requests, beside the inbox and never marked with it (T-0206)', async () => {
    renderNav(() => jsonResponse(200, effective(['approvals.type.read', 'approvals.request.read'])), '/approvals');
    await waitFor(() => expect(screen.queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument());
    // In the menu, then as a tab.
    const named = (name: string) => screen.getAllByRole('link', { name });
    expect(named('كل الطلبات')).toHaveLength(2);
    for (const all of named('كل الطلبات')) {
      expect(all).toHaveAttribute('href', '/all-requests');
      expect(all).not.toHaveAttribute('aria-current');
    }
    for (const inbox of named('الموافقات')) expect(inbox).toHaveAttribute('aria-current', 'page');
  });

  it('keeps every item when the permissions cannot be read (the server still decides)', async () => {
    renderNav(() => errorResponse(500, 'INTERNAL'));
    expect(await screen.findByRole('link', { name: 'الإعدادات' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'الموظفون' })).toBeInTheDocument();
  });
});

/** T-0184: a department head may hold the `employee` role only; what waits for him must be in his menu. */
describe('«الموافقات» in the menu of an employee', () => {
  function renderEmployeeNav(inbox: () => Response, currentPath = '/') {
    const { client, requests } = fakeApi({
      'GET /v1/auth/session': () =>
        jsonResponse(
          200,
          testSession({ memberships: [{ ...testSession().memberships[0]!, role_codes: ['employee'] }], permissions: ['approvals.type.read'] }),
        ),
      'GET /v1/approvals/inbox': inbox,
    });
    renderScreen(
      <SessionProvider>
        <MyPermissionsProvider>
          <NavLinks currentPath={currentPath} />
        </MyPermissionsProvider>
      </SessionProvider>,
      { client },
    );
    return requests;
  }
  const inbox = (items: unknown[]) => () => jsonResponse(200, { items, page: { has_more: false, next_cursor: null } });

  it('is listed after «طلباتي» when a request waits for him', async () => {
    const requests = renderEmployeeNav(inbox([{ id: 'r' }]));
    // Until the session is known the full menu is drawn; the employee's own menu has no employee list.
    await waitFor(() => expect(screen.queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument());
    expect(await screen.findByRole('link', { name: 'الموافقات' })).toHaveAttribute('href', '/approvals');
    const pages = screen.getAllByRole('link').map((link) => link.getAttribute('href'));
    expect(pages.indexOf('/approvals')).toBe(pages.indexOf('/requests') + 1);
    expect(requests.filter((request) => request.path.startsWith('/v1/approvals/inbox'))).toHaveLength(1);
  });

  it('is left out when nothing waits or the inbox cannot be read, and stays on the page itself', async () => {
    let asked = 0;
    const count = (answer: () => Response) => () => {
      asked += 1;
      return answer();
    };
    renderEmployeeNav(count(inbox([])));
    await waitFor(() => expect(asked).toBe(1));
    await act(async () => undefined);
    expect(screen.queryByRole('link', { name: 'الموافقات' })).not.toBeInTheDocument();
    cleanup();
    renderEmployeeNav(count(() => errorResponse(500, 'INTERNAL')));
    await waitFor(() => expect(asked).toBe(2));
    await act(async () => undefined);
    expect(screen.queryByRole('link', { name: 'الموافقات' })).not.toBeInTheDocument();
    cleanup();
    renderEmployeeNav(inbox([]), '/approvals');
    expect(await screen.findByRole('link', { name: 'الموافقات' })).toHaveAttribute('aria-current', 'page');
  });
});
