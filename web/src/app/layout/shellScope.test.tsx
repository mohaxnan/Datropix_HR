// The new look belongs to payroll only; menu, top bar and every other page stay as they were before T-0278.
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { Badge } from '@/modules/approvals/approvalsUi';
import { Sar } from '@/modules/payroll/payrollUi';
import { createStubApiClient, jsonResponse, testSession } from '@/test/apiStub';
import { CheckIcon } from 'lucide-react';
import { createI18n } from '../i18n';
import { AppProviders } from '../providers';
import { AppShell } from './AppShell';

/** A signed-in reader of payroll runs; the list of all settings cannot be read. */
const client = () =>
  createStubApiClient((request) => {
    const path = new URL(request.url).pathname;
    if (path === '/v1/auth/session') return jsonResponse(200, testSession());
    if (path === '/v1/settings/hub') return jsonResponse(503, { error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } });
    return jsonResponse(200, { status: 'OK', version: '0.1.0-test' });
  });

function open(path: string, dialog = false) {
  render(
    <AppProviders i18n={createI18n()} apiClient={client()}>
      <AppShell currentPath={path}>
        <Badge tone="success" icon={CheckIcon}>حالة</Badge>
        <Sar halalas={125000} unit />
        {dialog ? (
          <Dialog open>
            <DialogContent closeLabel="إغلاق" aria-describedby={undefined}>
              <DialogTitle>نافذة</DialogTitle>
            </DialogContent>
          </Dialog>
        ) : null}
      </AppShell>
    </AppProviders>,
  );
}

/** The menu as it was at 600c95a40: group name (null = none), then label and address in order. */
const MENU: [string | null, [string, string][]][] = [
  [null, [
    ['اليوم', '/'],
    ['المهام', '/tasks'],
  ]],
  ['خدماتي', [
    ['صفحتي', '/me'],
    ['دوامي', '/me/schedule'],
    ['قسائم راتبي', '/me/payslips'],
    ['مخالفاتي', '/me/violations'],
    ['صلاحياتي', '/me/access'],
    ['إشعارات البريد', '/me/email'],
  ]],
  ['الموظفون', [
    ['الموظفون', '/people/employees'],
    ['الهيكل التنظيمي', '/people/org'],
    ['نظرة على الهيكل', '/people/structure'],
    ['مخطط الموظفين', '/people/chart'],
    ['المسميات الوظيفية', '/people/positions'],
    ['التنقلات والتغييرات', '/people/job-changes'],
    ['وثائق قاربت على الانتهاء', '/people/expiring-documents'],
    ['قرارات العقود والتجربة', '/people/contract-reviews'],
    ['العهد', '/custody/assets'],
    ['طلبات العهد', '/custody/requests'],
    ['المخالفات والجزاءات', '/discipline/violations'],
    ['خطابات الموظفين', '/letters/manage'],
  ]],
  ['الطلبات', [
    ['طلباتي', '/requests'],
    ['الموافقات', '/approvals'],
    ['كل الطلبات', '/all-requests'],
    ['سلفي', '/loans/mine'],
    ['عهدتي', '/custody/mine'],
    ['خطاباتي', '/letters/mine'],
  ]],
  ['الإجازات', [
    ['إجازاتي', '/leave/mine'],
    ['تقويم الفريق', '/leave/calendar'],
    ['أرصدة الإجازات', '/leave/balances'],
  ]],
  ['الحضور والانصراف', [
    ['حضوري', '/time/attendance'],
    ['الاستئذان', '/time/short-absences'],
    ['طلبات العمل الإضافي', '/time/overtime-requests'],
    ['الحضور اليومي', '/time/board'],
    ['جدول الدوام', '/time/roster'],
    ['البصمات', '/time/punches'],
    ['قرارات الحضور اليومية', '/time/issues'],
    ['كشف الحضور الشهري', '/time/sheet'],
  ]],
  ['الرواتب', [
    ['شهر الرواتب', '/payroll/month'],
    ['مسيرات الرواتب', '/payroll/runs'],
    ['تصحيحات القسائم', '/payroll/corrections'],
    ['أسماء الإضافات والاستقطاعات', '/payroll/names'],
    ['السلف', '/loans/manage'],
    ['مستحقات نهاية الخدمة', '/eos/settlements'],
  ]],
  [null, [
    ['التقارير', '/reports'],
  ]],
  ['إدارة الشركة', [
    ['الإعدادات', '/admin/settings'],
  ]],
];

describe('the side menu', () => {
  it('has the links, the order and the group names of before', () => {
    open('/');
    const nav = within(screen.getByTestId('side-nav')).getByRole('navigation');
    const seen = [...nav.children].map((group) => [
      group.querySelector('p')?.textContent ?? null,
      [...group.querySelectorAll('a')].map((link) => [link.textContent.trim(), link.getAttribute('href')]),
    ]);
    expect(seen).toEqual(MENU);
  });
});

describe('the payroll look', () => {
  it.each(['/payroll', '/payroll/runs', '/payroll/runs/r1', '/payroll/runs/r1/payments'])('is on %s and on a dialog of it, not on the menu', (path) => {
    open(path, true);
    expect(document.querySelector('main')).toHaveAttribute('data-theme-scope', 'payroll');
    expect(screen.getByRole('dialog')).toHaveAttribute('data-theme-scope', 'payroll');
    expect(document.querySelector('[data-slot="dialog-overlay"]')).toHaveAttribute('data-theme-scope', 'payroll');
    expect(screen.getByTestId('side-nav').closest('[data-theme-scope]')).toBeNull();
    expect(screen.getByText('حالة')).toHaveClass('bg-chip-success');
    expect(document.querySelector('main [data-slot="riyal"]')).not.toBeNull();
  });

  it.each(['/payroll/pay-groups', '/payroll/calculation-settings', '/admin/settings/payroll', '/admin/settings/pay-components', '/admin/settings/eos'])('is on %s, which has the settings menu in the place of the side menu', async (path) => {
    open(path, true);
    expect(document.querySelector('main')).toHaveAttribute('data-theme-scope', 'payroll');
    expect(screen.getByRole('dialog')).toHaveAttribute('data-theme-scope', 'payroll');
    expect(screen.queryByTestId('side-nav')).toBeNull();
    expect(await screen.findByTestId('pay-settings-menu')).toBeInTheDocument();
  });

  it.each(['/admin/settings', '/admin/settings/general', '/admin/settings/attendance', '/admin/settings/leave', '/admin/request-types'])('%s keeps the side menu and the look of before', (path) => {
    open(path);
    expect(screen.getByTestId('side-nav')).toBeInTheDocument();
    expect(screen.queryByTestId('pay-settings-menu')).toBeNull();
    expect(document.querySelector('[data-theme-scope]')).toBeNull();
  });

  it.each(['/', '/people/employees', '/loans/manage', '/eos/settlements', '/payrolls'])('is not on %s', (path) => {
    open(path, true);
    expect(document.querySelector('[data-theme-scope]')).toBeNull();
    expect(screen.getByText('حالة')).toHaveClass('bg-success-bg');
    expect(document.querySelector('main [data-slot="riyal"]')).toBeNull();
    expect(document.querySelector('main')).toHaveTextContent('1,250.00 ر.س');
  });

  it('keeps its tabs above the payroll lists only', () => {
    open('/payroll/runs');
    const tabs = screen.getByRole('navigation', { name: 'صفحات الرواتب' });
    expect(within(tabs).getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual(['/payroll/runs', '/payroll/month', '/payroll/corrections', '/payroll/names']);
    expect(within(tabs).getByRole('link', { name: 'مسيرات الرواتب' })).toHaveAttribute('aria-current', 'page');
  });

  it.each(['/people/employees', '/payroll/runs/r1'])('has no tabs above %s', (path) => {
    open(path);
    expect(screen.queryByRole('navigation', { name: /^صفحات/ })).toBeNull();
  });
});
