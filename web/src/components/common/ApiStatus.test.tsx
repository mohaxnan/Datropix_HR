import type { ApiClient } from '@datropix/api-client';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { ApiClientProvider } from '@/lib/api';
import { API_HEALTH_INTERVAL_MS, checkApiHealth } from '@/lib/apiHealth';
import { createStubApiClient, jsonResponse } from '@/test/apiStub';
import { ApiStatus } from './ApiStatus';

function renderStatus(client: ApiClient, language: 'ar' | 'en' = 'ar') {
  const i18n = createI18n();
  void i18n.changeLanguage(language);
  render(
    <I18nextProvider i18n={i18n}>
      <ApiClientProvider client={client}>
        <ApiStatus />
      </ApiClientProvider>
    </I18nextProvider>,
  );
  return screen.getByRole('status');
}

type Detail = { field: string; code: string };
const errorBody = (code: string, details: Detail[] = []) => ({ error: { code, message: 'x', request_id: 'r1', details } });
/** The T-0035 contract answer when the database does not respond. */
const databaseDown = () =>
  jsonResponse(503, errorBody('SERVICE_UNAVAILABLE', [{ field: 'database', code: 'UNAVAILABLE' }]));

describe('checkApiHealth (generated client)', () => {
  it('calls GET /health through the generated client', async () => {
    const seen: string[] = [];
    const client = createStubApiClient((request) => {
      seen.push(`${request.method} ${new URL(request.url).pathname}`);
      return jsonResponse(200, { status: 'OK', version: '1' });
    });
    expect(await checkApiHealth(client)).toBe('ok');
    expect(seen).toEqual(['GET /health']);
  });

  it.each([
    ['200 OK, pre-T-0035 shape (no database field)', () => jsonResponse(200, { status: 'OK', version: '1' }), 'ok'],
    ['200 OK with database OK (T-0035 contract)', () => jsonResponse(200, { status: 'OK', version: '1', database: 'OK' }), 'ok'],
    ['200 with an unknown database value', () => jsonResponse(200, { status: 'OK', version: '1', database: 'X' }), 'down'],
    ['503 database UNAVAILABLE (T-0035 contract)', databaseDown, 'degraded'],
    ['503 without a database detail', () => jsonResponse(503, errorBody('SERVICE_UNAVAILABLE')), 'down'],
    ['500 naming the database (not 503)', () => jsonResponse(500, errorBody('INTERNAL', [{ field: 'database', code: 'UNAVAILABLE' }])), 'down'],
    ['503 non-JSON body (proxy page)', () => new Response('<html>Unavailable</html>', { status: 503 }), 'down'],
    ['500 non-JSON body (proxy page)', () => new Response('<html>Bad gateway</html>', { status: 502 }), 'down'],
    ['network failure', () => Promise.reject(new TypeError('Failed to fetch')), 'down'],
  ] as const)('%s → %s', async (_name, respond, expected) => {
    expect(await checkApiHealth(createStubApiClient(respond))).toBe(expected);
  });
});

describe('ApiStatus', () => {
  it('shows checking, then connected (Arabic)', async () => {
    let release: (response: Response) => void = () => {};
    const client = createStubApiClient(() => new Promise<Response>((resolve) => (release = resolve)));
    const status = renderStatus(client);
    expect(status).toHaveTextContent('حالة الاتصال بالنظام: جارٍ التحقق…');
    expect(status).toHaveAttribute('data-state', 'checking');

    release(jsonResponse(200, { status: 'OK', version: '1' }));
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'ok'));
    expect(status).toHaveTextContent('متصل');
    expect(status.className).toMatch(/bg-chip-success/);
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('shows unavailable with a labelled re-check button that calls the API again (English)', async () => {
    const respond = vi
      .fn<(request: Request) => Promise<Response>>()
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValue(jsonResponse(200, { status: 'OK', version: '1' }));
    const status = renderStatus(createStubApiClient(respond), 'en');

    await waitFor(() => expect(status).toHaveAttribute('data-state', 'down'));
    expect(status).toHaveTextContent('System connection: Unavailable');
    expect(status.className).toMatch(/bg-chip-danger/);

    await userEvent.setup().click(screen.getByRole('button', { name: 'Check the connection again' }));
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'ok'));
    expect(respond).toHaveBeenCalledTimes(2);
  });

  it('shows data temporarily unavailable when the API answers 503 database UNAVAILABLE', async () => {
    const status = renderStatus(createStubApiClient(databaseDown));
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'degraded'));
    expect(status).toHaveTextContent('البيانات غير متاحة مؤقتاً');
  });

  it('gives each state a different icon shape, not only a colour (WCAG 1.4.1)', async () => {
    let release: (response: Response) => void = () => {};
    const shapes = new Map<string, string>();
    const record = (status: HTMLElement) => {
      const svg = status.querySelector('svg');
      expect(svg).toHaveAttribute('aria-hidden', 'true');
      shapes.set(status.getAttribute('data-state') ?? '', svg?.innerHTML ?? '');
    };

    const pending = renderStatus(createStubApiClient(() => new Promise<Response>((resolve) => (release = resolve))));
    record(pending);
    expect(pending.querySelector('svg')?.getAttribute('class')).toMatch(/motion-reduce:animate-none/);
    release(jsonResponse(200, { status: 'OK', version: '1' }));
    await waitFor(() => expect(pending).toHaveAttribute('data-state', 'ok'));
    record(pending);
    cleanup();

    for (const [respond, expected] of [
      [databaseDown, 'degraded'],
      [() => Promise.reject(new TypeError('Failed to fetch')), 'down'],
    ] as const) {
      const status = renderStatus(createStubApiClient(respond));
      await waitFor(() => expect(status).toHaveAttribute('data-state', expected));
      record(status);
      cleanup();
    }

    expect([...shapes.keys()].sort()).toEqual(['checking', 'degraded', 'down', 'ok']);
    expect(new Set(shapes.values()).size).toBe(4);
  });

  it('manual re-check shows checking, keeps focus on the button when the answer is ok, and has a visible hint', async () => {
    let release: (response: Response) => void = () => {};
    const respond = vi
      .fn<(request: Request) => Promise<Response>>()
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockImplementation(() => new Promise<Response>((resolve) => (release = resolve)));
    const status = renderStatus(createStubApiClient(respond), 'en');
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'down'));

    const button = screen.getByRole('button', { name: 'Check the connection again' });
    expect(button).toHaveAttribute('title', 'Check the connection again');
    const user = userEvent.setup();
    await user.click(button);
    expect(status).toHaveAttribute('data-state', 'checking');

    release(jsonResponse(200, { status: 'OK', version: '1' }));
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'ok'));
    expect(button).toBeInTheDocument();
    expect(button).toHaveFocus();

    await user.tab();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('pauses polling while the tab is hidden and re-checks when it is visible again', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
    try {
      const respond = vi.fn(() => jsonResponse(200, { status: 'OK', version: '1' }));
      const status = renderStatus(createStubApiClient(respond));
      await waitFor(() => expect(status).toHaveAttribute('data-state', 'ok'));
      expect(respond).toHaveBeenCalledTimes(1);

      visibility.mockReturnValue('hidden');
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(API_HEALTH_INTERVAL_MS * 3);
      expect(respond).toHaveBeenCalledTimes(1);

      visibility.mockReturnValue('visible');
      document.dispatchEvent(new Event('visibilitychange'));
      await waitFor(() => expect(respond).toHaveBeenCalledTimes(2));
      await vi.advanceTimersByTimeAsync(API_HEALTH_INTERVAL_MS);
      await waitFor(() => expect(respond).toHaveBeenCalledTimes(3));
    } finally {
      visibility.mockRestore();
      vi.useRealTimers();
    }
  });
});
