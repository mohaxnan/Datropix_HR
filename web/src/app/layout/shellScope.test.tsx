// The new look belongs to payroll only; the menu has its own (navigation.test.tsx), and every other page stays as it was before T-0278.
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
