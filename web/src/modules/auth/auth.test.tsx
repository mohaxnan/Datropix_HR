import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { StrictMode } from 'react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { OTHER_TENANT_ID, TEST_TENANT_ID, testSession } from '@/test/apiStub';
import { errorResponse, fakeApi, jsonResponse } from '@/test/fakeApi';
import { browser } from './browser';
import { idpAccountLinks } from './idpAccount';
import { PENDING_LOGIN_KEY, readPendingLogin, savePendingLogin } from './pendingLogin';
import { safeReturnPath } from './returnTo';

type Handlers = Parameters<typeof fakeApi>[0];

const KEYCLOAK = 'http://localhost:58080/realms/datropix/protocol/openid-connect/auth?client_id=x&state=s1';

const twoCompanies = testSession({
  memberships: [
    { tenant_id: TEST_TENANT_ID, tenant_name_ar: 'شركة تجريبية', tenant_name_en: 'Demo Co.', role_codes: ['owner'], mfa_required: false },
    { tenant_id: OTHER_TENANT_ID, tenant_name_ar: 'شركة ثانية', tenant_name_en: 'Second Co.', role_codes: ['hr'], mfa_required: true },
  ],
});

function renderAt(path: string, handlers: Handlers, { locale = 'ar', strict = false }: { locale?: 'ar' | 'en'; strict?: boolean } = {}) {
  window.history.replaceState(null, '', path);
  const api = fakeApi({
    'GET /health': () => jsonResponse(200, { status: 'OK', version: 'dev', database: 'OK' }),
    'GET /v1/tenancy/company-profile': () => jsonResponse(200, { display_name_ar: 'شركة تجريبية', display_name_en: 'Demo Co.' }),
    ...handlers,
  });
  const i18n = createI18n();
  void i18n.changeLanguage(locale);
  const user = userEvent.setup();
  const tree = (
    <AppProviders i18n={i18n} apiClient={api.client}>
      <App />
    </AppProviders>
  );
  render(strict ? <StrictMode>{tree}</StrictMode> : tree);
  return { ...api, user };
}

const noSession = () => errorResponse(401, 'UNAUTHENTICATED');
const signedIn = (session = testSession()) => () => jsonResponse(200, session);

let assign: ReturnType<typeof vi.spyOn>;

beforeAll(async () => {
  await Promise.all([
    import('@/modules/today/TodayPage'),
    import('@/modules/company/CompanyPage'),
    import('./LoginPage'),
    import('./CallbackPage'),
    import('./SignedOutPage'),
    import('./ChooseCompanyPage'),
  ]);
}, 60_000);

beforeEach(() => {
  assign = vi.spyOn(browser, 'assign').mockImplementation(() => undefined);
});

afterEach(() => {
  assign.mockRestore();
  window.sessionStorage.clear();
  window.history.replaceState(null, '', '/');
});

describe('route guard + login redirect', () => {
  it('sends a visitor without a session to Keycloak via /v1/auth/login and remembers where to return', async () => {
    const { requests } = renderAt('/admin/company', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/login': () => jsonResponse(200, { authorize_url: KEYCLOAK, csrf_token: 'pre-csrf' }),
    });
    await waitFor(() => expect(assign).toHaveBeenCalledWith(KEYCLOAK));
    expect(window.location.pathname).toBe('/auth/login');
    expect(new URLSearchParams(window.location.search).get('next')).toBe('/admin/company');
    expect(requests.find((r) => r.path === '/v1/auth/login')?.body).toEqual({ purpose: 'LOGIN' });
    expect(readPendingLogin()).toMatchObject({ csrfToken: 'pre-csrf', returnTo: '/admin/company', tenantId: null });
    // The company page never rendered and never called the API.
    expect(requests.some((r) => r.path.startsWith('/v1/tenancy/'))).toBe(false);
    expect(screen.getByRole('heading', { level: 1, name: 'تسجيل الدخول' })).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });

  it('keeps nothing but the locale in localStorage (no token in the browser)', async () => {
    window.localStorage.clear();
    renderAt('/', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/login': () => jsonResponse(200, { authorize_url: KEYCLOAK, csrf_token: 'pre-csrf' }),
    });
    await waitFor(() => expect(assign).toHaveBeenCalled());
    expect(Object.keys(window.localStorage).filter((key) => key !== 'datropix.locale')).toEqual([]);
    expect(Object.keys(window.sessionStorage)).toEqual([PENDING_LOGIN_KEY]);
  });

  it('refuses an authorize_url that is not http(s) and shows the error with a retry', async () => {
    renderAt('/auth/login', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/login': () => jsonResponse(200, { authorize_url: 'javascript:alert(1)', csrf_token: 'pre-csrf' }),
    });
    expect(await screen.findByRole('heading', { name: 'تعذّر بدء تسجيل الدخول' })).toBeInTheDocument();
    expect(assign).not.toHaveBeenCalled();
    expect(readPendingLogin()).toBeNull();
    expect(screen.getByRole('button', { name: /إعادة المحاولة/ })).toBeInTheDocument();
  });

  it('shows the locked-out state on 429 RATE_LIMITED (wait, no instant retry)', async () => {
    renderAt('/auth/login', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/login': () => errorResponse(429, 'RATE_LIMITED'),
    });
    expect(await screen.findByRole('heading', { name: 'محاولات كثيرة' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /إعادة المحاولة/ })).not.toBeInTheDocument();
  });

  it('a session-check failure that is not 401 shows an error with retry, not the login', async () => {
    const { user } = renderAt('/', {
      'GET /v1/auth/session': (_r, call) => (call === 0 ? errorResponse(503, 'SERVICE_UNAVAILABLE') : jsonResponse(200, testSession())),
    });
    expect(await screen.findByRole('heading', { name: 'تعذّر التحقق من جلستك' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /إعادة المحاولة/ }));
    expect(await screen.findByTestId('side-nav')).toBeInTheDocument();
  });

  it('a signed-in visitor on /auth/login goes straight on to next', async () => {
    renderAt('/auth/login?next=/admin/company', { 'GET /v1/auth/session': signedIn() });
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    expect(assign).not.toHaveBeenCalled();
  });
});

describe('callback', () => {
  it('strips code/state from the URL, POSTs them with the pre-session CSRF token, then opens returnTo', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/admin/company', tenantId: null });
    const { requests } = renderAt('/auth/callback?code=c1&state=s1&session_state=x', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/callback': () =>
        jsonResponse(200, { result: 'SIGNED_IN', session: testSession(), authorize_url: null, csrf_token: null }),
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    const callback = requests.filter((r) => r.path === '/v1/auth/callback');
    expect(callback).toHaveLength(1);
    expect(callback[0]?.body).toEqual({ code: 'c1', state: 's1' });
    expect(callback[0]?.headers.get('X-CSRF-Token')).toBe('pre-csrf');
    expect(window.location.search).toBe('');
    expect(window.sessionStorage.getItem(PENDING_LOGIN_KEY)).toBeNull();
    // The account menu shows the company this session acts for.
    expect(await screen.findByRole('button', { name: 'حسابي: شركة تجريبية' })).toBeInTheDocument();
  });

  it('POSTs exactly once under StrictMode (double effects)', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/', tenantId: null });
    const { requests } = renderAt(
      '/auth/callback?code=c2&state=s2',
      {
        'GET /v1/auth/session': noSession,
        'POST /v1/auth/callback': () =>
          jsonResponse(200, { result: 'SIGNED_IN', session: testSession(), authorize_url: null, csrf_token: null }),
      },
      { strict: true },
    );
    expect(await screen.findByTestId('side-nav')).toBeInTheDocument();
    expect(requests.filter((r) => r.path === '/v1/auth/callback')).toHaveLength(1);
  });

  it('REDIRECT (MFA step-up) goes back to Keycloak with a fresh pre-session token', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/admin/audit', tenantId: null });
    renderAt('/auth/callback?code=c3&state=s3', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/callback': () =>
        jsonResponse(200, { result: 'REDIRECT', session: null, authorize_url: `${KEYCLOAK}&acr=2`, csrf_token: 'pre-csrf-2' }),
    });
    await waitFor(() => expect(assign).toHaveBeenCalledWith(`${KEYCLOAK}&acr=2`));
    expect(readPendingLogin()).toMatchObject({ csrfToken: 'pre-csrf-2', returnTo: '/admin/audit' });
  });

  it('401 from the callback → "not completed" with a start-again button', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/', tenantId: null });
    const { user } = renderAt('/auth/callback?code=c4&state=s4', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/callback': () => errorResponse(401, 'UNAUTHENTICATED'),
      'POST /v1/auth/login': () => jsonResponse(200, { authorize_url: KEYCLOAK, csrf_token: 'pre-csrf-3' }),
    });
    expect(await screen.findByRole('heading', { name: 'لم يكتمل تسجيل الدخول' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تسجيل الدخول من جديد' }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(KEYCLOAK));
  });

  it('Keycloak error=access_denied → cancelled state, no POST', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/', tenantId: null });
    const { requests } = renderAt('/auth/callback?error=access_denied&state=s5', { 'GET /v1/auth/session': noSession });
    expect(await screen.findByRole('heading', { name: 'أُلغي تسجيل الدخول' })).toBeInTheDocument();
    expect(requests.some((r) => r.path === '/v1/auth/callback')).toBe(false);
    expect(window.location.search).toBe('');
  });

  it('no pending login in this tab → invalid state, no POST', async () => {
    const { requests } = renderAt('/auth/callback?code=c6&state=s6', { 'GET /v1/auth/session': noSession });
    expect(await screen.findByRole('heading', { name: 'لم يكتمل تسجيل الدخول' })).toBeInTheDocument();
    expect(requests.some((r) => r.path === '/v1/auth/callback')).toBe(false);
  });
});

describe('tenant select', () => {
  it('after sign-in with two companies: choose one → POST /v1/auth/switch with the session CSRF header', async () => {
    savePendingLogin({ csrfToken: 'pre-csrf', returnTo: '/admin/company', tenantId: null });
    const switched = testSession({ ...twoCompanies, tenant_id: OTHER_TENANT_ID, csrf_token: 'csrf-2' });
    const { requests, user } = renderAt('/auth/callback?code=c7&state=s7', {
      'GET /v1/auth/session': noSession,
      'POST /v1/auth/callback': () =>
        jsonResponse(200, { result: 'SIGNED_IN', session: twoCompanies, authorize_url: null, csrf_token: null }),
      'POST /v1/auth/switch': () =>
        jsonResponse(200, { result: 'SIGNED_IN', session: switched, authorize_url: null, csrf_token: null }),
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'اختر الشركة' })).toBeInTheDocument();
    const list = screen.getByRole('list');
    const second = within(list).getByRole('button', { name: /شركة ثانية/ });
    expect(second).toHaveAccessibleDescription('يتطلب الدخول إليها رمز تحقق');
    await user.click(second);
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    const call = requests.find((r) => r.path === '/v1/auth/switch');
    expect(call?.body).toEqual({ tenant_id: OTHER_TENANT_ID });
    expect(call?.headers.get('X-CSRF-Token')).toBe('test-session-csrf');
    expect(await screen.findByRole('button', { name: 'حسابي: شركة ثانية' })).toBeInTheDocument();
  });

  it('choosing the current company just continues (no switch call)', async () => {
    const { requests, user } = renderAt('/auth/choose-company?next=/admin/company', {
      'GET /v1/auth/session': signedIn(twoCompanies),
    });
    await user.click(await screen.findByRole('button', { name: /شركة تجريبية/ }));
    expect(await screen.findByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    expect(requests.some((r) => r.path === '/v1/auth/switch')).toBe(false);
  });

  it('switch 404 → "no longer have access" message, list stays usable', async () => {
    const { user } = renderAt('/auth/choose-company', {
      'GET /v1/auth/session': signedIn(twoCompanies),
      'POST /v1/auth/switch': () => errorResponse(404, 'NOT_FOUND'),
    });
    await user.click(await screen.findByRole('button', { name: /شركة ثانية/ }));
    expect(await screen.findByText('لم تعد لديك صلاحية دخول هذه الشركة. اختر شركة أخرى.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /شركة ثانية/ })).toBeEnabled();
  });

  it('switch REDIRECT (company needs MFA) → Keycloak, the pending login names the company', async () => {
    const { user } = renderAt('/auth/choose-company?next=/admin/audit', {
      'GET /v1/auth/session': signedIn(twoCompanies),
      'POST /v1/auth/switch': () =>
        jsonResponse(200, { result: 'REDIRECT', session: null, authorize_url: KEYCLOAK, csrf_token: 'pre-csrf-4' }),
    });
    await user.click(await screen.findByRole('button', { name: /شركة ثانية/ }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(KEYCLOAK));
    expect(readPendingLogin()).toMatchObject({ csrfToken: 'pre-csrf-4', returnTo: '/admin/audit', tenantId: OTHER_TENANT_ID });
  });

  it('the account menu offers "switch company" only with more than one company', async () => {
    const { user } = renderAt('/', { 'GET /v1/auth/session': signedIn(twoCompanies) });
    await user.click(await screen.findByRole('button', { name: 'حسابي: شركة تجريبية' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تبديل الشركة' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'اختر الشركة' })).toBeInTheDocument();
    expect(new URLSearchParams(window.location.search).get('next')).toBeNull();
  });
});

describe('sign out + session end', () => {
  it('sign out → POST /v1/auth/logout with the CSRF header → our signed-out page', async () => {
    window.localStorage.setItem('datropix.until-sign-out.any.member-1', '1');
    window.sessionStorage.setItem('datropix.this-tab.sent.member-of-another', '1');
    const { requests, user } = renderAt('/', {
      'GET /v1/auth/session': signedIn(),
      'POST /v1/auth/logout': () => new Response(null, { status: 204 }),
    });
    await user.click(await screen.findByRole('button', { name: 'حسابي: شركة تجريبية' }));
    // What another membership left in this tab is gone once somebody is signed in (q1029-13).
    expect(window.sessionStorage.getItem('datropix.this-tab.sent.member-of-another')).toBeNull();
    window.sessionStorage.setItem('datropix.this-tab.sent.mine', '1');
    expect(screen.queryByRole('menuitem', { name: 'تبديل الشركة' })).not.toBeInTheDocument();
    await user.click(await screen.findByRole('menuitem', { name: 'تسجيل الخروج' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'سجّلت خروجك' })).toBeInTheDocument();
    // What was kept for the next visit is not for the next person.
    expect(window.localStorage.getItem('datropix.until-sign-out.any.member-1')).toBeNull();
    expect(window.sessionStorage.getItem('datropix.this-tab.sent.mine')).toBeNull();
    expect(window.location.pathname).toBe('/auth/signed-out');
    expect(requests.find((r) => r.path === '/v1/auth/logout')?.headers.get('X-CSRF-Token')).toBe('test-session-csrf');
    // GET requests never carry the CSRF header.
    expect(requests.find((r) => r.path === '/v1/auth/session')?.headers.get('X-CSRF-Token')).toBeNull();
  });

  it('sign-out failure → an alert dialog with retry; the user stays signed in', async () => {
    const { user } = renderAt('/', {
      'GET /v1/auth/session': signedIn(),
      'POST /v1/auth/logout': (_r, call) => (call === 0 ? errorResponse(500, 'INTERNAL') : new Response(null, { status: 204 })),
    });
    await user.click(await screen.findByRole('button', { name: 'حسابي: شركة تجريبية' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تسجيل الخروج' }));
    const dialog = await screen.findByRole('alertdialog', { name: 'تعذّر تسجيل الخروج' });
    await user.click(within(dialog).getByRole('button', { name: 'حاول مرة أخرى' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'سجّلت خروجك' })).toBeInTheDocument();
  });

  it('a 401 on a normal call while signed in → "session ended" page that returns here after sign-in', async () => {
    const { user } = renderAt('/admin/company', {
      'GET /v1/auth/session': signedIn(),
      'GET /v1/tenancy/company-profile': () => errorResponse(401, 'UNAUTHENTICATED'),
      'POST /v1/auth/login': () => jsonResponse(200, { authorize_url: KEYCLOAK, csrf_token: 'pre-csrf' }),
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'انتهت جلستك' })).toBeInTheDocument();
    expect(window.location.pathname).toBe('/auth/signed-out');
    await user.click(screen.getByRole('button', { name: 'تسجيل الدخول' }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(KEYCLOAK));
    expect(readPendingLogin()?.returnTo).toBe('/admin/company');
  });

  it('English: the signed-out page is LTR and in English', async () => {
    renderAt('/auth/signed-out', { 'GET /v1/auth/session': noSession }, { locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'You have signed out' })).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    window.localStorage.removeItem('datropix.locale');
  });
});

describe('helpers', () => {
  it('safeReturnPath accepts only in-app paths outside /auth', () => {
    expect(safeReturnPath('/admin/company?tab=x#y')).toBe('/admin/company?tab=x#y');
    for (const bad of [null, '', 'https://evil.example', '//evil.example/x', '/\\evil.example', 'admin', '/auth/login', '/auth']) {
      expect(safeReturnPath(bad)).toBe('/');
    }
  });

  it('pending login expires after 10 minutes and ignores malformed entries', () => {
    savePendingLogin({ csrfToken: 't', returnTo: '/', tenantId: null }, 1_000);
    expect(readPendingLogin(1_000 + 9 * 60_000)).not.toBeNull();
    expect(readPendingLogin(1_000 + 11 * 60_000)).toBeNull();
    window.sessionStorage.setItem(PENDING_LOGIN_KEY, '{"csrfToken":5}');
    expect(readPendingLogin()).toBeNull();
  });

  it('Keycloak account links: built from the configured base; unset or non-http → none', () => {
    expect(idpAccountLinks('http://localhost:58080/realms/datropix/account/')).toEqual({
      profile: 'http://localhost:58080/realms/datropix/account/',
      security: 'http://localhost:58080/realms/datropix/account/account-security/signing-in',
      devices: 'http://localhost:58080/realms/datropix/account/account-security/device-activity',
    });
    expect(idpAccountLinks('')).toBeNull();
    expect(idpAccountLinks('javascript:alert(1)')).toBeNull();
  });
});
