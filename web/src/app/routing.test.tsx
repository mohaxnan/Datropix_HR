import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { testSession } from '@/test/apiStub';
import { fakeApi, jsonResponse } from '@/test/fakeApi';
import { App } from './App';
import { routeFor } from './pages';
import { createI18n } from './i18n';
import { AppProviders } from './providers';
import { isCurrentPath, navigate } from './router';

function renderAt(path: string) {
  window.history.replaceState(null, '', path);
  const { client } = fakeApi({
    'GET /v1/auth/session': () => jsonResponse(200, testSession()),
    'GET /health': () => jsonResponse(200, { status: 'OK', version: 'dev', database: 'OK' }),
    'GET /v1/tenancy/company-profile': () => jsonResponse(200, { display_name_ar: 'شركة تجريبية', display_name_en: 'Demo Co.' }),
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: [] }),
  });
  const user = userEvent.setup();
  render(
    <AppProviders i18n={createI18n()} apiClient={client}>
      <App />
    </AppProviders>,
  );
  return { user };
}

// The pages are React.lazy chunks; a cold transform of a page module can take longer than findBy's 1 s
// default (QA #187 F2). Importing them once up front puts them in the module cache, so lazy() resolves
// at once and the tests no longer depend on transform speed.
beforeAll(async () => {
  await Promise.all([
    import('@/modules/today/TodayPage'),
    import('@/modules/company/CompanyPage'),
    import('@/modules/settings/SettingsHubPage'),
    import('@/modules/audit/AuditPage'),
    import('@/modules/home/NotFoundPage'),
  ]);
}, 60_000);

afterEach(() => window.history.replaceState(null, '', '/'));

describe('routing', () => {
  it('starts another page at its top and keeps the place for a filter of the same page', () => {
    const root = document.documentElement;
    window.history.replaceState(null, '', '/tasks');
    root.scrollTop = 900;
    navigate('/tasks?tab=mine');
    expect(root.scrollTop).toBe(900);
    navigate('/time/sheet');
    expect(root.scrollTop).toBe(0);
  });

  it('opens the company page at /admin/company with the settings menu and the way back (T-0280)', async () => {
    renderAt('/admin/company');
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    const menu = await screen.findByTestId('pay-settings-menu');
    expect(await within(menu).findByRole('link', { name: 'الوصول السريع' })).toHaveAttribute('href', '/admin/settings');
    expect(within(menu).getByRole('link', { name: 'عودة' })).toBeInTheDocument();
    expect(screen.queryByRole('navigation', { name: 'القائمة الرئيسية' })).not.toBeInTheDocument();
  });

  it('nav links navigate without a page load', async () => {
    const { user } = renderAt('/');
    await screen.findByRole('heading', { level: 1 });
    const nav = screen.getByRole('navigation', { name: 'القائمة الرئيسية' });
    await user.click(nav.querySelector('a[href="/admin/settings"]')!);
    expect(window.location.pathname).toBe('/admin/settings');
    expect(await screen.findByRole('heading', { level: 1, name: 'الإعدادات' })).toBeInTheDocument();
  });

  it('back/forward follow the history', async () => {
    renderAt('/');
    await screen.findByRole('heading', { level: 1 });
    act(() => navigate('/admin/company'));
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    act(() => {
      window.history.replaceState(null, '', '/nowhere');
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'الصفحة غير موجودة' })).toBeInTheDocument();
  });

  it('maps paths to pages (trailing slash tolerated)', () => {
    expect(routeFor('/admin/audit')).toBe(routeFor('/admin/audit/'));
    expect(routeFor('/admin/users')).toBe(routeFor('/admin/users/'));
    expect(routeFor('/admin/users')).not.toBe(routeFor('/does-not-exist'));
    expect(routeFor('/admin/users-x')).toBe(routeFor('/does-not-exist'));
  });

  it('isCurrentPath matches the page and pages under it, home exactly', () => {
    expect(isCurrentPath('/', '/')).toBe(true);
    expect(isCurrentPath('/', '/admin/company')).toBe(false);
    expect(isCurrentPath('/admin/company', '/admin/company/x')).toBe(true);
    expect(isCurrentPath('/admin/company', '/admin/companyx')).toBe(false);
  });
});
