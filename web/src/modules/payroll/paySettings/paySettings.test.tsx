import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { lastPlace, rememberPlace } from '@/app/layout/cameFrom';
import { grantedPermissions, PERMISSION } from '@/lib/permissions';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { isSettingsPath } from '@/lib/themeScope';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { SECTIONS } from '@/modules/settings/settingsSections';
import { allSettings, setting } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { GroupRoles } from '../payGroups/GroupRoles';
import { matches, otherItems, partOf, payItems } from './menuModel';
import { SettingsMenu, SettingsMenuBar } from './SettingsMenu';

// The menu of the payroll settings and its pages (T-0280 S1): entries by right, search, the way back, every state.

const PAY = ['payroll.run.read', 'payroll.run.manage', 'eos.settlement.read'];
const section = (name: string) => ({ section: name, can_change: true, changed_count: null, last_changed_at: null, last_changed_by: null, list_count: null });
const hub = (...names: string[]) => ({ 'GET /v1/settings/hub': () => jsonResponse(200, { sections: names.map(section) }) });
const links = () => screen.getAllByRole('link').map((link) => link.textContent);

function openMenu(path = '/payroll/pay-groups', codes: string[] = PAY, handlers: Parameters<typeof fakeApi>[0] = hub('COMPANY', 'ATTENDANCE', 'LEAVE', 'ROLES', 'PAYROLL')) {
  return renderScreen(<SettingsMenu currentPath={path} />, { client: fakeApi(handlers).client, permissions: grantedPermissions(codes) });
}

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/pay-groups');
  rememberPlace('/payroll/runs?month=2026-12');
});
afterEach(() => window.history.replaceState(null, '', '/'));

describe('the menu', () => {
  it('has the payroll entries, and of the other settings only those the server lists', async () => {
    openMenu();
    expect(await screen.findByRole('link', { name: 'الإجازات' })).toHaveAttribute('href', '/admin/settings/leave');
    expect(links()).toEqual([
      'عودة',
      'الوصول السريع',
      'المنشأة',
      'الوصول والأمان',
      'الحضور والانصراف',
      'الإجازات',
      'مسير الرواتب والتعويضات',
      'إعدادات مجموعات الرواتب',
      'مكونات الراتب',
      'تسوية الإجازات ومكافأة نهاية الخدمة',
      'سياسات الرواتب المرتبطة بالحضور',
    ]);
  });

  it.each([
    ['/payroll/pay-groups/9d1', 'إعدادات مجموعات الرواتب'],
    ['/payroll/calculation-settings', 'إعدادات مجموعات الرواتب'],
    ['/admin/settings/pay-components', 'مكونات الراتب'],
    ['/admin/settings/eos', 'تسوية الإجازات ومكافأة نهاية الخدمة'],
    ['/admin/settings/payroll', 'سياسات الرواتب المرتبطة بالحضور'],
  ])('marks the page that is open: %s', (path, name) => {
    openMenu(path);
    expect(screen.getAllByRole('link').filter((link) => link.getAttribute('aria-current') === 'page').map((link) => link.textContent)).toEqual([name]);
  });

  it('shows no entry whose page this reader may not open', () => {
    const only = (...codes: string[]) => payItems((code) => codes.includes(code)).map(({ key, href }) => [key, href]);
    expect(only('payroll.component.manage')).toEqual([
      ['components', '/admin/settings/pay-components'],
      ['attendancePolicies', '/admin/settings/payroll'],
    ]);
    // The loan policy is read with the settings, and by who manages loans.
    expect(only('loans.loan.manage')).toEqual([['components', '/admin/settings/pay-components']]);
    expect(only('platform.settings.read').map(([key]) => key)).toEqual(['components', 'attendancePolicies']);
    expect(only('eos.rule.manage')).toEqual([['eos', '/admin/settings/eos']]);
    expect(only('payroll.run.read').map(([key]) => key)).toEqual(['groups', 'components', 'attendancePolicies']);
    expect(only()).toEqual([]);
  });

  it.each([
    ['/admin/settings/general', '', 'عام والتاريخ'],
    ['/admin/settings/attendance', '', 'قواعد الحضور'],
    ['/admin/leave', '', 'أنواع الإجازات'],
    ['/admin/leave', '?tab=holidays', 'العطل الرسمية'],
    ['/admin/settings/security', '', 'الدخول والأمان'],
    ['/admin/settings/alerts', '', 'التنبيهات'],
    ['/admin/request-types/t1', '', 'أنواع الطلبات والموافقات'],
    ['/admin/roles/lookup', '', 'من يستطيع ماذا؟'],
    ['/people/fields', '', 'حقول الموظف الإضافية'],
    ['/discipline/table', '', 'جدول المخالفات'],
  ])('opens the entry of %s%s with its pages, marks the page and closes payroll', async (path, search, name) => {
    window.history.replaceState(null, '', `${path}${search}`);
    openMenu(path, PAY, hub('COMPANY', 'ORG', 'GENERAL', 'ATTENDANCE', 'LEAVE', 'SECURITY', 'ALERTS', 'REQUEST_TYPES', 'ROLES', 'DISCIPLINE'));
    await screen.findByRole('link', { name });
    expect(screen.getAllByRole('link').filter((link) => link.getAttribute('aria-current') === 'page').map((link) => link.textContent)).toEqual([name]);
    expect(screen.getByRole('link', { name: 'مسير الرواتب والتعويضات' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'مكونات الراتب' })).toBeNull();
  });

  it('reaches every page of the settings from the menu, and each has the menu itself', () => {
    const all = SECTIONS.map(({ section: card }) => card as string);
    const { basics, hr } = otherItems(new Set(all), () => true);
    const inMenu = [...basics, ...hr].flatMap(({ pages }) => pages.map(({ href }) => href));
    expect(new Set(inMenu).size).toBe(inMenu.length);
    const daily = ['/people/org', '/people/positions'];
    expect(inMenu.filter((href) => !isSettingsPath(href.split('?')[0]!))).toEqual(daily);
    // What the settings home leads to and the menu does not: the payroll pages, the names and the custody items of the daily work.
    const home = SECTIONS.flatMap((def) => [def.href, ...def.links.map(({ href }) => href)]);
    const pay = payItems(() => true).map(({ href }) => href);
    expect([...new Set(home)].filter((href) => !inMenu.includes(href) && !pay.includes(href.split('?')[0]!))).toEqual(['/payroll/names', '/payroll/calculation-settings', '/custody/assets']);
  });

  it('shows no page whose right the reader lacks', () => {
    const { basics } = otherItems(new Set(['ORG', 'ALERTS']), () => false);
    expect(basics.map(({ key, pages }) => [key, pages.map(({ href }) => href)])).toEqual([
      ['company', ['/people/org', '/people/work-locations']],
      ['people', ['/people/fields', '/people/groups']],
      ['requests', ['/admin/settings/alerts', '/admin/alerts']],
    ]);
  });

  it('works without the list of the other settings', async () => {
    openMenu('/admin/settings/eos', PAY, { 'GET /v1/settings/hub': () => errorResponse(500, 'INTERNAL') });
    expect(await screen.findByRole('link', { name: 'إعدادات مجموعات الرواتب' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'الوصول السريع' })).toHaveAttribute('href', '/admin/settings');
    expect(screen.queryByRole('link', { name: 'المنشأة' })).toBeNull();
  });

  it('finds an entry by its name or by what is set on its page, and says when there is none', async () => {
    const { user } = openMenu();
    const box = screen.getByRole('searchbox', { name: 'بحث في الإعدادات' });
    await user.type(box, 'اجر اليوم');
    expect(links().slice(0, 3)).toEqual(['عودة', 'مسير الرواتب والتعويضات', 'إعدادات مجموعات الرواتب']);
    expect(screen.getByRole('link', { name: /^إعدادات حساب الرواتب/ })).toHaveAttribute('href', '/payroll/calculation-settings');
    await user.clear(box);
    await user.type(box, 'لا شيء هكذا');
    expect(screen.getByText('لا نتائج مطابقة.')).toBeInTheDocument();
    expect(links()).toEqual(['عودة']);
    await user.clear(box);
    expect(screen.queryByText('لا نتائج مطابقة.')).toBeNull();
    expect(screen.getByRole('link', { name: 'مكونات الراتب' })).toBeInTheDocument();
  });

  it.each([
    ['إجازة', 'الإجازات'],
    ['leave', 'الإجازات'],
    ['overtime', 'سياسات الرواتب المرتبطة بالحضور'],
    ['الساعات', 'سياسات الرواتب المرتبطة بالحضور'],
    ['خصم', 'مكونات الراتب'],
  ])('finds what %s stands for in the Arabic screen', async (word, name) => {
    const { user } = openMenu();
    await screen.findByRole('link', { name: 'الإجازات' });
    await user.type(screen.getByRole('searchbox'), word);
    expect(screen.getByRole('link', { name })).toBeInTheDocument();
  });

  it('finds the pay components by the name they had before (q985-4)', async () => {
    const { user } = openMenu();
    await user.type(screen.getByRole('searchbox'), 'مكوّنات الأجر والتأمينات');
    expect(await screen.findByRole('link', { name: 'مكونات الراتب' })).toHaveAttribute('href', '/admin/settings/pay-components');
  });

  it('finds every list and single setting too, by the words of the settings home', async () => {
    const { user } = openMenu('/admin/settings', PAY, { ...hub('ATTENDANCE', 'LEAVE'), 'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: allSettings() }) });
    expect(screen.getByRole('link', { name: 'الوصول السريع' })).toHaveAttribute('aria-current', 'page');
    await screen.findByRole('link', { name: 'الإجازات' });
    await user.keyboard('/');
    const box = screen.getByRole('searchbox');
    expect(box).toHaveFocus();
    await user.type(box, 'العطل الرسمية');
    expect(screen.getByRole('link', { name: /^العطل الرسمية/ })).toHaveAttribute('href', '/admin/leave?tab=holidays');
    await user.clear(box);
    await user.type(box, 'دقائق السماح');
    expect(await screen.findByRole('link', { name: /^دقائق السماح الشهرية/ })).toHaveAttribute('href', '/admin/settings/attendance?focus=payroll.late_allowance_minutes');
    // A setting of a section this reader may not open is not found.
    await user.clear(box);
    await user.type(box, 'مدة الجلسة');
    expect(screen.getByText('لا نتائج مطابقة.')).toBeInTheDocument();
  });

  it('goes back to the page the reader came from', () => {
    openMenu();
    expect(lastPlace()).toBe('/payroll/runs?month=2026-12');
    expect(screen.getByRole('link', { name: 'عودة' })).toHaveAttribute('href', '/payroll/runs?month=2026-12');
  });

  it('on a phone it is a panel that closes when an entry is chosen', async () => {
    const { user } = renderScreen(<SettingsMenuBar currentPath="/payroll/pay-groups" />, { client: fakeApi(hub('LEAVE')).client, permissions: grantedPermissions(PAY) });
    await user.click(screen.getByRole('button', { name: 'قائمة الإعدادات' }));
    const panel = within(await screen.findByRole('dialog', { name: 'الإعدادات' }));
    await user.click(panel.getByRole('link', { name: 'مكونات الراتب' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(window.location.pathname + window.location.search).toBe('/admin/settings/pay-components');
  });

  it('knows its own pages from all others', () => {
    for (const path of ['/admin/settings/general', '/admin/settings/leave', '/payroll/runs', '/payroll/pay-groupsx']) expect(partOf(path)).toBeNull();
    expect(matches('الاجازات', 'الإجازات')).toBe(true);
    expect(matches('ساعه سعر', 'سعر الساعة')).toBe(true);
    expect(matches('ساعه دقيقه', 'سعر الساعة')).toBe(false);
  });
});

describe('the pages in the menu', () => {
  const NAMES = { items: [] };
  const RATES = { 'GET /v1/payroll/gosi/rates': () => errorResponse(500, 'INTERNAL') };
  const tabs = () => within(screen.getByRole('navigation', { name: 'أقسام الصفحة' })).getAllByRole('link');

  function openSection(address: string, codes: string[], handlers: Parameters<typeof fakeApi>[0] = {}) {
    window.history.replaceState(null, '', address);
    return renderScreen(<SettingsRoutePage />, {
      client: fakeApi({ 'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: allSettings() }), 'GET /v1/payroll/names': () => jsonResponse(200, NAMES), ...RATES, ...handlers }).client,
      permissions: grantedPermissions(codes),
    });
  }

  it('the payroll settings of the company keep every setting they had, under two headings', async () => {
    const settings = [...allSettings(), setting('payroll.overtime_day_hours', 'PAYROLL', 'STRING', 'EIGHT_OR_CONTRACT'), setting('payroll.receipt_reminder_days', 'PAYROLL', 'INTEGER', 3)];
    openSection('/admin/settings/payroll', ['platform.settings.read', 'platform.settings.update', 'payroll.run.read', 'time.shift.manage'], {
      'GET /v1/tenancy/settings': () => jsonResponse(200, { settings }),
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'سياسات الرواتب المرتبطة بالحضور' })).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'احتساب الساعة' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'صرف الراتب' })).toBeInTheDocument();
    for (const name of ['ساعات اليوم عند حساب أجر الساعة الإضافية', 'تذكير الموظف بتأكيد استلام راتبه (بالأيام)', 'رقم الإعفاء من صرف الأجور عن طريق البنك', 'تاريخ الإعفاء']) {
      expect(screen.getAllByText(name).length, name).toBeGreaterThan(0);
    }
    expect(screen.getByRole('link', { name: 'افتح إعدادات الحضور' })).toHaveAttribute('href', '/admin/settings/attendance');
  });

  it('end of service and the wage of leave paid out have a tab each, with nothing left out', async () => {
    const client = createMockApiClient(createSettingsHandlers());
    const open = (address: string) => {
      window.history.replaceState(null, '', address);
      return renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['eos.settlement.read']) });
    };
    const reward = open('/admin/settings/eos');
    expect((await screen.findAllByText('أجر المكافأة')).length).toBeGreaterThan(0);
    expect(tabs().map((tab) => [tab.textContent, tab.getAttribute('aria-current')])).toEqual([
      ['تسوية نهاية الخدمة', 'page'],
      ['مخالصة الإجازة', null],
    ]);
    expect(screen.queryByText('أجر بدل الإجازة')).toBeNull();
    reward.unmount();
    open('/admin/settings/eos?tab=leave');
    expect((await screen.findAllByText('أجر بدل الإجازة')).length).toBeGreaterThan(0);
    expect(screen.queryByText('أجر المكافأة')).toBeNull();
  });

  it('the end-of-service rules are under their new name', async () => {
    openSection('/admin/settings/eos', ['eos.settlement.read']);
    expect(await screen.findByRole('heading', { level: 1, name: 'تسوية الإجازات ومكافأة نهاية الخدمة' })).toBeInTheDocument();
  });
});

describe('who approves the run', () => {
  const TYPES = '/v1/approvals/request-types';
  const types = (...codes: string[]) => ({ [`GET ${TYPES}`]: () => jsonResponse(200, { items: codes.map((code) => ({ id: 't1', code, active: true })) }) });
  const step = (role_code: string) => ({ actor: 'ROLE', role_code });
  const chain = (id: string, steps: unknown[], active = true) => ({ id, name: 'مسار', active, priority: 1, is_default: true, conditions: null, steps });
  const open = (handlers: Parameters<typeof fakeApi>[0]) =>
    renderScreen(<GroupRoles />, { client: fakeApi(handlers).client, permissions: grantedPermissions([PERMISSION.approvalsUse]) });

  it('shows the steps of the path in use, in order, and leads to the page that changes it', async () => {
    open({ ...types('leave', 'payroll_run'), [`GET ${TYPES}/t1/chains`]: () => jsonResponse(200, { items: [chain('c1', [step('hr_admin'), step('owner')]), chain('c2', [step('hr_admin')], false)] }) });
    const steps = within(await screen.findByRole('list')).getAllByRole('listitem');
    expect(steps).toHaveLength(2);
    expect(steps[0]).toHaveTextContent(/^1/);
    expect(steps[1]).toHaveTextContent(/^2/);
    expect(screen.getByRole('link', { name: 'عرض مسار الموافقة وتعديله' })).toHaveAttribute('href', expect.stringContaining('t1'));
  });

  it('several paths in use are not said to be one', async () => {
    open({ ...types('payroll_run'), [`GET ${TYPES}/t1/chains`]: () => jsonResponse(200, { items: [chain('c1', [step('owner')]), chain('c2', [step('hr_admin')])] }) });
    expect(await screen.findByText(/أكثر من مسار، وتحدد شروط كل مسار/)).toBeInTheDocument();
    expect(screen.queryByText(/^مسار واحد/)).toBeNull();
    expect(screen.getAllByRole('list')).toHaveLength(2);
  });

  it('says when no path is in use, and when the type is not among those of this reader', async () => {
    const none = open({ ...types('payroll_run'), [`GET ${TYPES}/t1/chains`]: () => jsonResponse(200, { items: [chain('c2', [step('owner')], false)] }) });
    expect(await screen.findByText('لا يوجد مسار مفعّل لاعتماد المسير.')).toBeInTheDocument();
    none.unmount();
    open(types('leave'));
    expect(await screen.findByText('لا يظهر لك طلب اعتماد المسير بين أنواع الطلبات.')).toBeInTheDocument();
  });

  it('a path that cannot be read is not said to be missing, and can be asked for again', async () => {
    open({ ...types('payroll_run'), [`GET ${TYPES}/t1/chains`]: () => errorResponse(500, 'INTERNAL') });
    expect(await screen.findByRole('button', { name: /إعادة المحاولة|حاول/ })).toBeInTheDocument();
    expect(screen.queryByText('لا يوجد مسار مفعّل لاعتماد المسير.')).toBeNull();
  });
});
