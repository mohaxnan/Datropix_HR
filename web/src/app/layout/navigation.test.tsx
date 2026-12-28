import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import { PermissionsProvider } from '@/lib/permissions';
import { healthyApiClient } from '@/test/apiStub';
import { createI18n } from '../i18n';
import { AppProviders } from '../providers';
import { ROUTE_PERMISSIONS } from '../routePermissions';
import { AppShell } from './AppShell';
import { COMPANY_NAV, COMPANY_NAV_FOOT, SELF_SERVICE_NAV, positionOf } from './navModel';
import { NAV_STORAGE_KEY } from './SideNav';

const MENU = 'القائمة الرئيسية';

function open(path: string, codes?: readonly string[]) {
  const shell = <AppShell currentPath={path}>page</AppShell>;
  const user = userEvent.setup();
  const view = render(
    <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>
      {codes ? <PermissionsProvider value={{ can: (code) => codes.includes(code) }}>{shell}</PermissionsProvider> : shell}
    </AppProviders>,
  );
  const rail = screen.getByTestId('side-nav');
  return { user, rail, view, links: () => within(rail).getAllByRole('link') };
}

afterEach(() => window.localStorage.clear());

describe('side navigation (T-0278 S1)', () => {
  it('lists the sections in the approved order, the payroll pages always open under theirs', () => {
    const { links } = open('/');
    expect(links().map((link) => link.textContent.trim())).toEqual([
      'الرئيسية',
      'الطلبات',
      'الموظفون',
      'الحضور والإجازات',
      'مسير الرواتب',
      'مسير الرواتب',
      'المخالصة النهائية',
      'مركز التحليلات',
      'المهام',
      'خدماتي',
      'الإعدادات',
    ]);
  });

  it('closes and opens by its button only, keeps the names when closed, and remembers the choice', async () => {
    const { user, rail, view } = open('/people/employees');
    const button = within(rail).getByRole('button', { name: 'طيّ القائمة' });
    expect(button).toHaveAttribute('aria-expanded', 'true');
    await user.click(button);
    expect(rail).toHaveAttribute('data-state', 'closed');
    expect(within(rail).getByRole('button', { name: 'توسيع القائمة' })).toHaveAttribute('aria-expanded', 'false');
    const people = within(rail).getByRole('link', { name: 'الموظفون' });
    expect(people).toHaveAttribute('title', 'الموظفون');
    expect(within(rail).queryByRole('link', { name: 'المخالصة النهائية' })).not.toBeInTheDocument();
    await user.hover(people);
    expect(rail).toHaveAttribute('data-state', 'closed');
    expect(window.localStorage.getItem(NAV_STORAGE_KEY)).toBe('closed');
    view.unmount();
    expect(open('/').rail).toHaveAttribute('data-state', 'closed');
  });

  it('fills a page of the menu and outlines a section', () => {
    const { rail } = open('/payroll/runs');
    const [section, page] = within(rail).getAllByRole('link', { name: 'مسير الرواتب' });
    expect(section).toHaveAttribute('aria-current', 'true');
    expect(section!.className).toContain('bg-sidebar');
    expect(section!.className).toContain('border-primary');
    expect(page).toHaveAttribute('aria-current', 'page');
    expect(page!.className).toContain('bg-primary');
  });

  it('shows only what the reader may open: a section without a page of his is gone', () => {
    const { rail } = open('/', ['payroll.run.read']);
    expect(within(rail).getAllByRole('link', { name: 'مسير الرواتب' })).toHaveLength(2);
    expect(within(rail).queryByRole('link', { name: 'المخالصة النهائية' })).not.toBeInTheDocument();
    expect(within(rail).queryByRole('link', { name: 'الموظفون' })).not.toBeInTheDocument();
    expect(within(rail).queryByRole('link', { name: 'الإعدادات' })).not.toBeInTheDocument();
  });

  it('puts every page that needs a right in one section, and marks it there', () => {
    const groups = [...COMPANY_NAV, COMPANY_NAV_FOOT];
    for (const path of Object.keys(ROUTE_PERMISSIONS)) expect(positionOf(groups, path), path).not.toBeNull();
    expect(positionOf(groups, '/people/grades')?.entry.labelKey).toBe('nav.admin.settings');
    expect(positionOf(groups, '/people/employees/1')?.entry.labelKey).toBe('nav.people.group');
    expect(positionOf(groups, '/loans/mine')?.entry.labelKey).toBe('nav.me.group');
    expect(positionOf(groups, '/loans/some-loan')?.entry.labelKey).toBe('nav.people.group');
    expect(positionOf(groups, '/nowhere')).toBeNull();
  });
});

describe('pages of a section', () => {
  const tabs = (name: string) => screen.queryByRole('navigation', { name });

  it('are tabs above each of them, the shown one marked', async () => {
    open('/time/sheet');
    const strip = tabs('صفحات الحضور والإجازات');
    expect(within(strip!).getAllByRole('link')).toHaveLength(7);
    expect(within(strip!).getByRole('link', { current: 'page' })).toHaveTextContent('كشف الحضور الشهري');
    await waitFor(() => expect(screen.getByRole('navigation', { name: MENU })).toBeInTheDocument());
  });

  it('follow the rights and stay away from a page under one of them', () => {
    const { view } = open('/payroll/runs', ['payroll.run.read']);
    expect(within(tabs('صفحات مسير الرواتب')!).getAllByRole('link')).toHaveLength(3);
    view.unmount();
    open('/payroll/runs/some-run');
    expect(tabs('صفحات مسير الرواتب')).toBeNull();
  });
});

/**
 * Every address of the menu as it was before T-0278 S1 (q954-1). A fixed list on purpose: whoever moves the menu again must
 * keep a way to each of these pages, or take its line out here knowingly.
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
const OLD_SELF_SERVICE_MENU = [
  '/', '/tasks', '/me/payslips', '/leave/mine', '/me/schedule', '/time/attendance', '/time/short-absences', '/time/overtime-requests',
  '/requests', '/letters/mine', '/custody/mine', '/loans/mine', '/me/violations', '/me/access', '/me/email',
];
/** Settings pages outside `/admin/settings`: reached from the hub, and marked as settings. */
const OLD_SETTINGS_AREA = [
  '/admin/company', '/people/work-locations', '/people/business-units', '/people/grades', '/people/areas', '/people/prehire-form', '/people/groups',
  '/admin/roles', '/admin/users', '/admin/request-types', '/admin/leave', '/admin/time', '/discipline/table', '/admin/letter-templates', '/admin/alerts', '/admin/audit',
];

describe('the addresses of the old menu (q954-1)', () => {
  const pagesOf = (groups: typeof COMPANY_NAV) =>
    groups.flatMap(({ entries }) => entries.flatMap((entry) => [entry, ...(entry.sub ?? [])].flatMap(({ pages }) => pages.map(({ href }) => href))));

  it('each is still a page of the menu, once', () => {
    const pages = pagesOf([...COMPANY_NAV, COMPANY_NAV_FOOT]);
    expect(OLD_MENU.filter((href) => !pages.includes(href))).toEqual([]);
    expect(new Set(pages).size).toBe(pages.length);
    expect(OLD_SELF_SERVICE_MENU.filter((href) => !pagesOf(SELF_SERVICE_NAV).includes(href))).toEqual([]);
  });

  it('the settings pages still mark the settings', () => {
    const elsewhere = OLD_SETTINGS_AREA.filter((href) => positionOf([...COMPANY_NAV, COMPANY_NAV_FOOT], href)?.entry.labelKey !== 'nav.admin.settings');
    expect(elsewhere).toEqual([]);
  });
});
