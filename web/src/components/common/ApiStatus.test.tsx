import type { ApiClient } from '@datropix/api-client';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { ApiClientProvider } from '@/lib/api';
import { checkApiHealth } from '@/lib/apiHealth';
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

const errorBody = (code: string) => ({ error: { code, message: 'x', request_id: 'r1', details: [] } });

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
    ['200 OK, today’s shape (no db field)', () => jsonResponse(200, { status: 'OK', version: '1' }), 'ok'],
    ['200 OK with db ok (T-0035 shape)', () => jsonResponse(200, { status: 'OK', version: '1', db: 'ok' }), 'ok'],
    ['503 with db unavailable (T-0035 shape)', () => jsonResponse(503, { status: 'OK', version: '1', db: 'unavailable' }), 'degraded'],
    ['503 standard error body', () => jsonResponse(503, errorBody('SERVICE_UNAVAILABLE')), 'down'],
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
    expect(status.className).toMatch(/bg-success-bg/);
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
    expect(status.className).toMatch(/bg-danger-bg/);

    await userEvent.setup().click(screen.getByRole('button', { name: 'Check the connection again' }));
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'ok'));
    expect(respond).toHaveBeenCalledTimes(2);
  });

  it('shows partly working when the database is reported unavailable', async () => {
    const status = renderStatus(
      createStubApiClient(() => jsonResponse(503, { status: 'OK', version: '1', db: 'unavailable' })),
    );
    await waitFor(() => expect(status).toHaveAttribute('data-state', 'degraded'));
    expect(status).toHaveTextContent('يعمل جزئياً');
  });
});
