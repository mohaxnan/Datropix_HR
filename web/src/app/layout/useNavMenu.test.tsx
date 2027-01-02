import { renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it } from 'vitest';
import { PermissionsProvider, grantedPermissions } from '@/lib/permissions';
import { createStubApiClient, jsonResponse, testSession } from '@/test/apiStub';
import { createI18n } from '../i18n';
import { AppProviders } from '../providers';
import { useNavMenu } from './useNavMenu';

// The menu of the named attendance reviewer of a pay group (T-0288, q1131-2): only the list of sheets says who he is.

const failure = (status: number, code: string) => jsonResponse(status, { error: { code, message: 'x', request_id: 'r', details: [] } });

/** `sheets` answers the list of one month; the calls for it are counted by month. */
function menu(sheets: (month: string, call: number) => Response) {
  const asked: string[] = [];
  const client = createStubApiClient((request) => {
    const url = new URL(request.url);
    if (url.pathname === '/v1/auth/session') return jsonResponse(200, testSession());
    if (url.pathname !== '/v1/time/sheets') return failure(403, 'FORBIDDEN');
    asked.push(url.searchParams.get('month')!);
    return sheets(asked.at(-1)!, asked.length);
  });
  const i18n = createI18n();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <AppProviders i18n={i18n} apiClient={client}>
      <PermissionsProvider value={grantedPermissions(['platform.task.read'])}>{children}</PermissionsProvider>
    </AppProviders>
  );
  const { result, rerender } = renderHook(({ path }) => useNavMenu(path), { wrapper, initialProps: { path: '/' } });
  return { asked, go: (path: string) => rerender({ path }), hasSheet: () => result.current.entries.some(({ pages }) => pages?.some(({ href }) => href === '/time/sheet')) };
}
const list = (own: boolean) => jsonResponse(200, { items: [{ pay_group: own ? { id: 'g', name_ar: 'أ', name_en: 'A' } : null }] });

describe('the sheets in the menu of a named reviewer', () => {
  it('are there when his group has a sheet of its own only in the month before', async () => {
    let first = '';
    const { asked, hasSheet } = menu((month) => list(month < (first ||= month)));
    await waitFor(() => expect(hasSheet()).toBe(true));
    expect(new Set(asked).size).toBe(3);
  });

  it('come after a read that failed, on the next page', async () => {
    const { asked, go, hasSheet } = menu((_, call) => (call === 1 ? failure(500, 'INTERNAL') : list(true)));
    await waitFor(() => expect(asked).toHaveLength(1));
    expect(hasSheet()).toBe(false);
    go('/tasks');
    await waitFor(() => expect(hasSheet()).toBe(true));
  });

  it('stay out for whoever reviews none, who is asked about once', async () => {
    const { asked, go, hasSheet } = menu(() => failure(403, 'FORBIDDEN'));
    await waitFor(() => expect(asked).toHaveLength(1));
    await new Promise((done) => setTimeout(done, 50));
    go('/tasks');
    await new Promise((done) => setTimeout(done, 50));
    expect(asked).toHaveLength(1);
    expect(hasSheet()).toBe(false);
  });
});
