import { configure, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '@datropix/api-client';
import { App } from '@/app/App';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createUsersDb, createUsersHandlers } from '@/mocks/usersHandlers';
import { errorResponse, fakeApi, jsonResponse } from '@/test/fakeApi';
import { browser } from './browser';
import { readPendingLogin } from './pendingLogin';

configure({ asyncUtilTimeout: 8_000 });

const KEYCLOAK = 'https://id.example.test/realms/datropix/protocol/openid-connect/auth?prompt=login';
const START = {
  authorize_url: KEYCLOAK,
  csrf_token: 'invite-pre-csrf',
  email: 'new.hire@example.test',
  expires_at: '2026-12-28T09:00:00Z',
  tenant_name_ar: 'شركة تجريبية',
  tenant_name_en: 'Demo Co.',
};

let assign: ReturnType<typeof vi.spyOn>;

beforeAll(async () => {
  await import('./AcceptInvitePage');
}, 60_000);

beforeEach(() => {
  assign = vi.spyOn(browser, 'assign').mockImplementation(() => undefined);
});

afterEach(() => {
  assign.mockRestore();
  window.sessionStorage.clear();
  window.history.replaceState(null, '', '/');
});

function renderAt(path: string, client: ApiClient, locale: 'ar' | 'en' = 'ar') {
  window.history.replaceState(null, '', path);
  const i18n = createI18n();
  void i18n.changeLanguage(locale);
  const user = userEvent.setup();
  render(
    <AppProviders i18n={i18n} apiClient={client}>
      <App />
    </AppProviders>,
  );
  return { user };
}

describe('invite link page /invite/accept (T-0093 part 3)', () => {
  it('removes the token from the address bar at once, POSTs it, shows company + address, then leaves for Keycloak', async () => {
    const { client, requests } = fakeApi({ 'POST /v1/auth/invite': () => jsonResponse(200, START) });
    const { user } = renderAt('/invite/accept?token=tok-abc-123', client);
    await waitFor(() => expect(window.location.search).toBe(''));
    expect(window.location.pathname).toBe('/invite/accept');
    expect(await screen.findByText('new.hire@example.test')).toHaveAttribute('dir', 'ltr');
    expect(screen.getByRole('heading', { level: 1, name: /دعوة للانضمام إلى.*شركة تجريبية/ })).toBeInTheDocument();
    expect(requests.filter((r) => r.path === '/v1/auth/invite').map((r) => r.body)).toEqual([{ token: 'tok-abc-123' }]);
    // No session request, no app shell: the person is not a user of the company yet.
    expect(requests.some((r) => r.path === '/v1/auth/session')).toBe(false);
    expect(screen.queryByRole('navigation', { name: 'القائمة الرئيسية' })).not.toBeInTheDocument();
    expect(assign).not.toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: 'متابعة لتسجيل الدخول' }));
    expect(assign).toHaveBeenCalledWith(KEYCLOAK);
    // The pre-session CSRF token waits for the callback page; nothing about the invitation is kept.
    expect(readPendingLogin()).toMatchObject({ csrfToken: 'invite-pre-csrf', returnTo: '/', tenantId: null });
    expect(JSON.stringify(window.sessionStorage)).not.toContain('tok-abc-123');
  });

  it.each([
    ['unknown, used, revoked or expired (404)', () => errorResponse(404, 'NOT_FOUND')],
    ['malformed (400)', () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'token', code: 'INVALID_VALUE' }])],
    ['refused (403)', () => errorResponse(403, 'FORBIDDEN')],
  ])('a link that is %s gets one generic sentence that never says why', async (_case, answer) => {
    const { client } = fakeApi({ 'POST /v1/auth/invite': answer });
    renderAt('/invite/accept?token=tok-old', client);
    expect(await screen.findByText('لا يمكن استخدام رابط الدعوة')).toBeInTheDocument();
    expect(screen.getByText(/قد يكون الرابط ناقصاً، أو انتهت صلاحيته، أو استُخدم من قبل، أو أُلغيت الدعوة/)).toBeInTheDocument();
    expect(window.location.search).toBe('');
    expect(screen.queryByRole('button', { name: 'إعادة المحاولة' })).not.toBeInTheDocument();
    expect(assign).not.toHaveBeenCalled();
  });

  it('no token in the link → the same sentence, and nothing is sent', async () => {
    const { client, requests } = fakeApi({});
    renderAt('/invite/accept', client);
    expect(await screen.findByText('لا يمكن استخدام رابط الدعوة')).toBeInTheDocument();
    expect(requests.some((r) => r.path === '/v1/auth/invite')).toBe(false);
  });

  it('the server down (503) offers a retry that sends the token again (kept in memory only)', async () => {
    const { client, requests } = fakeApi({
      'POST /v1/auth/invite': (_request, call) => (call === 0 ? errorResponse(503, 'SERVICE_UNAVAILABLE') : jsonResponse(200, START)),
    });
    const { user } = renderAt('/invite/accept?token=tok-retry', client);
    await user.click(await screen.findByRole('button', { name: /إعادة المحاولة|حاول مرة أخرى/ }));
    expect(await screen.findByText('new.hire@example.test')).toBeInTheDocument();
    expect(requests.filter((r) => r.path === '/v1/auth/invite').map((r) => r.body)).toEqual([{ token: 'tok-retry' }, { token: 'tok-retry' }]);
    expect(window.location.search).toBe('');
  });

  it('works against the mock that follows the server rules (an open link), in English', async () => {
    const db = createUsersDb();
    renderAt('/invite/accept?token=tok-open-0001', createMockApiClient(createUsersHandlers(db)), 'en');
    expect(await screen.findByRole('heading', { level: 1, name: /Invitation to join.*Demo Co\./ })).toBeInTheDocument();
    expect(screen.getByText('new.hire@example.test')).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
  });

  it('an expired link in the mock answers the generic sentence', async () => {
    const db = createUsersDb();
    db.tokens.set('tok-expired', '0e960000-0000-4000-8000-000000000002');
    renderAt('/invite/accept?token=tok-expired', createMockApiClient(createUsersHandlers(db)));
    expect(await screen.findByText('لا يمكن استخدام رابط الدعوة')).toBeInTheDocument();
  });
});
