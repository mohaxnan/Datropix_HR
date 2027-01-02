import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// The page table is a file of its own (`pages.tsx`): what is seen when it does not come, and who never asks for it (q1052-1, -3).

/** How often the file was asked for, and how many of the first tries fail. */
let asked = 0;
let failing = 0;

beforeEach(() => {
  asked = 0;
  failing = 0;
  // `App` keeps the request for as long as the page is open: every test starts the app anew.
  vi.resetModules();
  vi.doMock('./pages', () => {
    asked += 1;
    if (asked <= failing) throw new Error('the file did not come');
    return { RoutedPage: () => <h1>the page</h1> };
  });
  // React and the boundary report what was thrown.
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
});
afterEach(() => {
  vi.doUnmock('./pages');
  vi.restoreAllMocks();
  window.history.replaceState(null, '', '/');
});

async function start(path: string, signedIn = true) {
  window.history.replaceState(null, '', path);
  const [{ App }, { AppProviders }, { createI18n }, { createStubApiClient, healthyApiClient, jsonResponse }] = await Promise.all([import('./App'), import('./providers'), import('./i18n'), import('@/test/apiStub')]);
  const nobody = () => createStubApiClient(() => jsonResponse(401, { error: { code: 'UNAUTHENTICATED', message: 'x', request_id: 'r-1', details: [] } }));
  render(
    <AppProviders i18n={createI18n()} apiClient={signedIn ? healthyApiClient() : nobody()}>
      <App />
    </AppProviders>,
  );
}

describe('the page table', () => {
  it('that does not come the first time is asked for again, and the page opens', async () => {
    failing = 1;
    await start('/');
    expect(await screen.findByRole('heading', { name: 'the page' }, { timeout: 4000 })).toBeInTheDocument();
    expect(asked).toBe(2);
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('that never comes is said, with a way to load the app again', async () => {
    failing = Number.POSITIVE_INFINITY;
    await start('/');
    expect(await screen.findByRole('alert', undefined, { timeout: 4000 })).toBeInTheDocument();
    expect(screen.getByRole('button')).toBeInTheDocument();
  });

  it.each([
    ['/auth/login', 0],
    ['/auth/signed-out', 0],
    // The session opens here: its page comes next.
    ['/auth/callback', 1],
  ])('without a session is asked for at %s: %i', async (path, times) => {
    await start(path, false);
    // The page itself stands there: nothing moves on from it any more.
    await screen.findByRole('heading', { level: 1 }, { timeout: 4000 });
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(window.location.pathname).toBe(path);
    expect(asked).toBe(times);
  });
});
