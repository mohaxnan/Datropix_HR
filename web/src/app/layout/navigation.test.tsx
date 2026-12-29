import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import { PermissionsProvider } from '@/lib/permissions';
import { healthyApiClient } from '@/test/apiStub';
import { createI18n } from '../i18n';
import { AppProviders } from '../providers';
import { ROUTE_PERMISSIONS, mayListRoute } from '../routePermissions';
import { AppShell } from './AppShell';
import { COMPANY_NAV, COMPANY_NAV_FOOT, SELF_SERVICE_NAV, positionOf } from './navModel';
import { NAV_STORAGE_KEY } from './SideNav';
import { FOLDED_STORAGE_KEY } from './useFoldedSections';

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
  it('lists the sections in the approved order, with the approved payroll entries first under theirs', () => {
    const { rail } = open('/');
    const names = (links: HTMLElement[]) => links.map((link) => link.textContent.trim());
    const sections = within(rail).getAllByRole('link').filter((link) => link.querySelector('svg'));
    expect(names(sections)).toEqual([
      'الرئيسية',
      'الطلبات',
      'الموظفون',
      'الحضور والإجازات',
      'مسير الرواتب',
      'مركز التحليلات',
      'خدماتي',
      'المهام',
      'الإعدادات',
    ]);
    expect(names(within(within(rail).getByRole('list', { name: 'مسير الرواتب' })).getAllByRole('link'))).toEqual([
      'مسير الرواتب',
      'المخالصة النهائية',
      'شهر الرواتب',
      'تصحيحات القسائم',
      'أسماء الإضافات والحسميات',
      'السلف',
    ]);
  });

  it('folds a section by its button, from the keyboard too, and remembers it on this device', async () => {
    const { user, rail, view } = open('/people/chart');
    const fold = (within_: HTMLElement, name: string) => within(within_).getByRole('button', { name });
    const time = fold(rail, 'صفحات الحضور والإجازات');
    expect(time).toHaveAttribute('aria-expanded', 'true');
    time.focus();
    await user.keyboard('{Enter}');
    expect(time).toHaveAttribute('aria-expanded', 'false');
    expect(within(rail).queryByRole('link', { name: 'البصمات' })).not.toBeInTheDocument();
    expect(within(rail).getByRole('link', { name: 'الحضور والإجازات' })).toBeInTheDocument();
    // The section of the current page does not fold.
    const people = fold(rail, 'صفحات الموظفون');
    expect(people).toHaveAttribute('aria-disabled', 'true');
    await user.click(people);
    expect(people).toHaveAttribute('aria-expanded', 'true');
    expect(within(rail).getByRole('link', { current: 'page' })).toHaveTextContent('مخطط الموظفين');
    view.unmount();

    const again = open('/');
    expect(fold(again.rail, 'صفحات الحضور والإجازات')).toHaveAttribute('aria-expanded', 'false');
    expect(fold(again.rail, 'صفحات الموظفون')).toHaveAttribute('aria-expanded', 'true');
    again.view.unmount();

    const inside = open('/time/punches');
    expect(within(inside.rail).getByRole('link', { current: 'page' })).toHaveTextContent('البصمات');
    inside.view.unmount();

    const last = open('/');
    await last.user.click(fold(last.rail, 'صفحات الحضور والإجازات'));
    expect(within(last.rail).getByRole('link', { name: 'البصمات' })).toBeInTheDocument();
    expect(window.localStorage.getItem(FOLDED_STORAGE_KEY)).toBe('');
  });

  it('marks the page itself, not a shorter address and not a shortcut to it', () => {
    const { rail, view } = open('/me/payslips');
    expect(within(rail).getByRole('link', { current: 'page' })).toHaveTextContent('قسائم راتبي');
    view.unmount();
    const loans = open('/loans/manage');
    expect(within(within(loans.rail).getByRole('list', { name: 'الموظفون' })).getByRole('link', { current: 'page' })).toHaveTextContent('السلف');
    expect(within(loans.rail).getAllByRole('link', { current: 'page' })).toHaveLength(1);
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

  const shown = (codes?: readonly string[]) => new Set(open('/', codes).links().map((link) => link.getAttribute('href')));

  it('each is a link in sight for a reader with every right', () => {
    const hrefs = shown();
    expect(OLD_MENU.filter((href) => !hrefs.has(href))).toEqual([]);
  });

  it('a payroll officer sees all of his, and nothing he may not open', () => {
    const codes = ['payroll.run.read', 'payroll.run.manage', 'loans.loan.manage', 'eos.settlement.read'];
    const can = (code: string) => codes.includes(code);
    const his = OLD_MENU.filter((href) => mayListRoute(href, can));
    expect(his).toEqual(expect.arrayContaining(['/payroll/month', '/payroll/runs', '/payroll/corrections', '/payroll/names', '/loans/manage', '/eos/settlements']));
    expect([...shown(codes)].sort()).toEqual([...his].sort());
  });

  it('the settings pages still mark the settings', () => {
    const elsewhere = OLD_SETTINGS_AREA.filter((href) => positionOf([...COMPANY_NAV, COMPANY_NAV_FOOT], href)?.entry.labelKey !== 'nav.admin.settings');
    expect(elsewhere).toEqual([]);
  });
});
