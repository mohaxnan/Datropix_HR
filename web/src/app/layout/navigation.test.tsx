import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { useTellMenuPlace } from '@/lib/menuPlace';
import { PermissionsProvider } from '@/lib/permissions';
import { SessionProvider } from '@/modules/auth/session';
import { createStubApiClient, healthyApiClient, jsonResponse, testSession } from '@/test/apiStub';
import { createI18n } from '../i18n';
import { AppProviders } from '../providers';
import { ROUTE_PERMISSIONS, mayListRoute } from '../routePermissions';
import { AppShell } from './AppShell';
import { COMPANY_NAV, menuFor, positionOf } from './navModel';
import { NAV_STORAGE_KEY } from './SideNav';
import { SECTIONS_STORAGE_KEY } from './useOpenSections';

function open(path: string, codes?: readonly string[]) {
  const shell = <AppShell currentPath={path}>page</AppShell>;
  const user = userEvent.setup();
  const view = render(
    <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>
      {codes ? <PermissionsProvider value={{ can: (code) => codes.includes(code) }}>{shell}</PermissionsProvider> : shell}
    </AppProviders>,
  );
  return { user, rail: screen.getByTestId('side-nav'), view };
}

/** Someone who holds only the employee role. */
async function openAsEmployee(path = '/', waiting = false) {
  const session = testSession({ memberships: [{ ...testSession().memberships[0]!, role_codes: ['employee'] }] });
  const client = createStubApiClient((request) => {
    const { pathname } = new URL(request.url);
    if (pathname === '/v1/auth/session') return jsonResponse(200, session);
    if (pathname === '/v1/approvals/inbox') return jsonResponse(200, { items: waiting ? [{ id: 'r' }] : [], page: { has_more: false, next_cursor: null } });
    return jsonResponse(200, { status: 'OK', version: 'test' });
  });
  const user = userEvent.setup();
  render(
    <AppProviders i18n={createI18n()} apiClient={client}>
      <SessionProvider>
        <AppShell currentPath={path}>page</AppShell>
      </SessionProvider>
    </AppProviders>,
  );
  const rail = screen.getByTestId('side-nav');
  await within(rail).findByRole('link', { name: 'قسائم راتبي' });
  return { user, rail };
}

const names = (links: HTMLElement[]) => links.map((link) => link.textContent.trim());
/** The links with an icon: the entries themselves, not the pages under them. */
const entries = (rail: HTMLElement) => within(rail).getAllByRole('link').filter((link) => link.querySelector('svg'));
const toggle = (rail: HTMLElement) => within(rail).getByRole('button', { name: 'القائمة الكاملة' });
const fold = (rail: HTMLElement, section: string) => within(rail).getByRole('button', { name: `صفحات ${section}` });

/** Opens every section, then reads the addresses in sight. */
async function reachable({ user, rail }: { user: ReturnType<typeof userEvent.setup>; rail: HTMLElement }) {
  for (const button of within(rail).queryAllByRole('button', { expanded: false })) await user.click(button);
  return new Set(within(rail).getAllByRole('link').map((link) => link.getAttribute('href')!));
}

afterEach(() => window.localStorage.clear());

describe('the side menu (T-0281)', () => {
  it('lists the sections in the approved order; only payroll is open at first', () => {
    const { rail } = open('/');
    expect(names(entries(rail))).toEqual(['الرئيسية', 'الطلبات', 'الموظفون', 'الحضور والإجازات', 'مسير الرواتب', 'مركز التحليلات', 'الإعدادات']);
    expect(within(rail).getAllByRole('link')).toHaveLength(7 + 6);
    const payroll = within(rail).getByRole('list', { name: 'مسير الرواتب' });
    expect(names(within(payroll).getAllByRole('link'))).toEqual([
      'مسير الرواتب',
      'المخالصة النهائية',
      'شهر الرواتب',
      'تصحيحات القسائم',
      'أسماء الإضافات والخصومات',
      'السلف',
    ]);
    expect(payroll.querySelector('svg')).toBeNull();
    expect(within(rail).queryByRole('button', { name: 'صفحات مسير الرواتب' })).toBeNull();
  });

  it('opens and folds a section by its button, from the keyboard too, and remembers it on this device', async () => {
    const { user, rail, view } = open('/');
    fold(rail, 'الموظفون').focus();
    await user.keyboard('{Enter}');
    expect(fold(rail, 'الموظفون')).toHaveAttribute('aria-expanded', 'true');
    expect(within(rail).getByRole('link', { name: 'مخطط الموظفين' })).toBeInTheDocument();
    view.unmount();

    const again = open('/');
    expect(fold(again.rail, 'الموظفون')).toHaveAttribute('aria-expanded', 'true');
    await again.user.click(fold(again.rail, 'الموظفون'));
    expect(within(again.rail).queryByRole('link', { name: 'مخطط الموظفين' })).toBeNull();
    expect(window.localStorage.getItem(SECTIONS_STORAGE_KEY)).toBe('');
  });

  it('shows the pages of the section of the current page: the section outlined, the page filled', () => {
    const { rail } = open('/time/sheet');
    const section = within(rail).getByRole('link', { name: 'الحضور والإجازات' });
    expect(section).toHaveAttribute('aria-current', 'true');
    expect(section).toHaveClass('border-nav-active');
    const page = within(rail).getByRole('link', { current: 'page' });
    expect(page).toHaveTextContent('كشف الحضور الشهري');
    expect(page).toHaveClass('bg-nav-active');
  });

  it('fills an entry that is the page itself, and outlines the analytics', () => {
    const home = open('/');
    expect(within(home.rail).getByRole('link', { current: 'page' })).toHaveClass('bg-nav-active');
    expect(fold(home.rail, 'الرئيسية')).toHaveAttribute('aria-expanded', 'false');
    home.view.unmount();
    const reports = open('/reports');
    expect(within(reports.rail).getByRole('link', { current: 'page' })).toHaveClass('border-nav-active');
  });

  it('opens and collapses by its round button only, keeps the names when collapsed, and remembers it', async () => {
    const { user, rail, view } = open('/people/employees');
    expect(toggle(rail)).toHaveAttribute('aria-expanded', 'true');
    await user.click(toggle(rail));
    expect(rail).toHaveAttribute('data-state', 'collapsed');
    expect(toggle(rail)).toHaveAttribute('aria-expanded', 'false');
    const people = within(rail).getByRole('link', { name: 'الموظفون' });
    expect(people).toHaveAttribute('title', 'الموظفون');
    expect(people).toHaveAttribute('aria-current', 'page');
    expect(people).toHaveClass('bg-nav-active');
    expect(within(rail).getAllByRole('link')).toHaveLength(7);
    await user.hover(people);
    expect(rail).toHaveAttribute('data-state', 'collapsed');
    expect(window.localStorage.getItem(NAV_STORAGE_KEY)).toBe('collapsed');
    view.unmount();
    expect(open('/').rail).toHaveAttribute('data-state', 'collapsed');
  });

  it('says "page" on a collapsed icon only when it leads to the page shown', () => {
    window.localStorage.setItem(NAV_STORAGE_KEY, 'collapsed');
    const time = open('/time/sheet');
    const icon = within(time.rail).getByRole('link', { name: 'الحضور والإجازات' });
    expect(icon).toHaveAttribute('href', '/time/board');
    expect(icon).toHaveAttribute('aria-current', 'true');
    expect(icon).toHaveClass('bg-nav-active');
    time.view.unmount();
    expect(within(open('/reports').rail).getByRole('link', { name: 'مركز التحليلات' })).toHaveAttribute('aria-current', 'page');
  });

  it("marks the reader's own loan under his requests, and the management of loans under payroll (q981-2)", () => {
    const LOAN = '/loans/a0000000-0000-4000-8000-000000000001';
    const marked = (path: string, may: (href: string) => boolean = () => true) => {
      const position = positionOf(menuFor({ selfService: false, approves: false, may }), path);
      return [position?.entry.labelKey, position?.href];
    };
    const own = ['nav.approvals.group', '/loans/mine'];
    expect(marked('/loans')).toEqual(own);
    expect(marked(`${LOAN}/consent`)).toEqual(own);
    expect(marked(LOAN, (href) => href !== '/loans/manage')).toEqual(own);
    // Who manages loans: until the page says that it is his own.
    expect(marked(LOAN)).toEqual(['nav.payroll.section', undefined]);
    expect(marked('/loans/manage')).toEqual(['nav.payroll.section', '/loans/manage']);
    expect(marked('/loans/missing-consent')).toEqual(['nav.payroll.section', undefined]);
  });

  it('marks the place a page tells for as long as it is shown (q981-2)', () => {
    function OwnLoan() {
      useTellMenuPlace('/loans/mine');
      return null;
    }
    const shell = (page: ReactNode) => (
      <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>
        <AppShell currentPath="/loans/a0000000-0000-4000-8000-000000000001">{page}</AppShell>
      </AppProviders>
    );
    const { rerender } = render(shell(<OwnLoan />));
    const rail = within(screen.getByTestId('side-nav'));
    expect(rail.getByRole('link', { current: 'page' })).toHaveTextContent('سلفي');
    rerender(shell(null));
    expect(rail.queryByRole('link', { current: 'page' })).toBeNull();
    expect(rail.getByRole('link', { current: true })).toHaveTextContent('مسير الرواتب');
  });

  it('gives an employee a short menu, his own services first', async () => {
    const { rail } = await openAsEmployee();
    expect(names(entries(rail))).toEqual(['صفحتي', 'الطلبات', 'الحضور والإجازات', 'قسائم راتبي', 'مخالفاتي', 'المهام']);
  });

  it('puts every page that needs a right in one section, and marks it there', () => {
    for (const path of Object.keys(ROUTE_PERMISSIONS)) expect(positionOf(COMPANY_NAV, path), path).not.toBeNull();
    const section = (path: string) => positionOf(COMPANY_NAV, path)?.entry.labelKey;
    expect(section('/people/grades')).toBe('nav.admin.settings');
    expect(section('/people/employees/1')).toBe('nav.people.group');
    expect(section('/loans/mine')).toBe('nav.approvals.group');
    expect(section('/payroll/runs/some-run')).toBe('nav.payroll.section');
    expect(section('/me/schedule')).toBe('nav.time.group');
    // No link of their own (T-0270): reached from the requests and from the trip policies.
    expect(section('/trips/mine')).toBe('nav.approvals.group');
    expect(section('/trips/manage')).toBe('nav.payroll.section');
    expect(section('/tickets/mine')).toBe('nav.approvals.group');
    expect(section('/tickets/manage')).toBe('nav.payroll.section');
    expect(section('/nowhere')).toBeUndefined();
  });

  it('opens the sheets and the issues to the named attendance reviewer of a pay group, and to nobody else (T-0288)', () => {
    const hrefs = (reviewsSheets: boolean, selfService: boolean) =>
      menuFor({ selfService, approves: false, reviewsSheets, may: (href) => !['/time/issues', '/time/sheet'].includes(href) }).entries.flatMap(({ pages }) => (pages ?? []).map(({ href }) => href));
    for (const selfService of [true, false]) {
      expect(hrefs(true, selfService)).toEqual(expect.arrayContaining(['/time/issues', '/time/sheet']));
      expect(hrefs(false, selfService)).not.toContain('/time/sheet');
      expect(hrefs(false, selfService)).not.toContain('/time/issues');
    }
  });
});

/**
 * Every address of the menu as it was before T-0281. A fixed list on purpose: whoever moves the menu again must keep a
 * way to each of these pages, or take its line out here knowingly.
 */
const OLD_MENU = [
  '/', '/tasks',
  '/me', '/me/schedule', '/me/payslips', '/me/violations', '/me/access', '/me/email',
  '/people/employees', '/people/org', '/people/structure', '/people/chart', '/people/positions', '/people/job-changes',
  '/people/expiring-documents', '/people/contract-reviews', '/custody/assets', '/custody/requests', '/discipline/violations', '/letters/manage',
  '/requests', '/approvals', '/all-requests', '/loans/mine', '/custody/mine', '/letters/mine',
  '/leave/mine', '/leave/calendar', '/leave/balances',
  '/time/attendance', '/time/short-absences', '/time/overtime-requests', '/time/board', '/time/roster', '/time/punches', '/time/issues', '/time/sheet',
  '/payroll/month', '/payroll/runs', '/payroll/corrections', '/payroll/names', '/loans/manage', '/eos/settlements',
  '/reports', '/admin/settings',
];
const OLD_EMPLOYEE_MENU = [
  '/', '/tasks', '/me/payslips', '/leave/mine', '/me/schedule', '/time/attendance', '/time/short-absences', '/time/overtime-requests',
  '/requests', '/letters/mine', '/custody/mine', '/loans/mine', '/me/violations', '/me/access', '/me/email',
];
/** Settings pages outside `/admin/settings`: reached from the hub, and marked as settings. */
const OLD_SETTINGS_AREA = [
  '/admin/company', '/people/work-locations', '/people/business-units', '/people/grades', '/people/areas', '/people/prehire-form', '/people/groups',
  '/admin/roles', '/admin/users', '/admin/request-types', '/admin/leave', '/admin/time', '/discipline/table', '/admin/letter-templates', '/admin/alerts', '/admin/audit',
];
const ROLES: Record<string, readonly string[]> = {
  'no rights of his own': [],
  'a manager': ['approvals.type.read', 'leave.request.read', 'time.attendance.read'],
  'an HR officer': ['people.employee.read', 'people.employee.write', 'custody.asset.read', 'custody.assignment.manage', 'discipline.violation.read', 'letters.letter.revoke', 'approvals.request.read', 'leave.request.read', 'time.attendance.read', 'time.punch.manage', 'reports.headcount.read'],
  'a payroll officer': ['payroll.run.read', 'payroll.run.manage', 'loans.loan.manage', 'eos.settlement.read', 'reports.payroll.read'],
  'an auditor': ['platform.audit.read'],
};

describe('the links of the menu before T-0281', () => {
  it('all are there for a reader with every right, and no other', async () => {
    expect([...(await reachable(open('/')))].sort()).toEqual([...OLD_MENU].sort());
  });

  it.each(Object.entries(ROLES))('%s has the same links as before', async (_role, codes) => {
    const before = OLD_MENU.filter((href) => mayListRoute(href, (code) => codes.includes(code)));
    expect([...(await reachable(open('/', codes)))].sort()).toEqual(before.sort());
  });

  it('the roles above differ', () => {
    const counts = Object.values(ROLES).map((codes) => OLD_MENU.filter((href) => mayListRoute(href, (code) => codes.includes(code))).length);
    expect(new Set(counts).size).toBe(counts.length);
  });

  it('an employee has the same links as before, and the approvals when one waits for him', async () => {
    expect([...(await reachable(await openAsEmployee()))].sort()).toEqual([...OLD_EMPLOYEE_MENU].sort());
  });

  it('an employee with something to decide has the approvals as an entry of its own', async () => {
    const { rail } = await openAsEmployee('/', true);
    expect(await within(rail).findByRole('link', { name: 'الموافقات' })).toHaveAttribute('href', '/approvals');
  });

  it('the settings pages still mark the settings', () => {
    expect(OLD_SETTINGS_AREA.filter((href) => positionOf(COMPANY_NAV, href)?.entry.labelKey !== 'nav.admin.settings')).toEqual([]);
  });
});
