import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';

// The one question to a company that asked for no paper with a sick leave (T-0229).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.leaveRead, PERMISSION.leaveManage]);

function setup({ asks = true } = {}) {
  const db = createLeaveDb();
  db.asksPaper = asks;
  const saved: unknown[] = [];
  const settings = http.patch('*/v1/tenancy/settings', async ({ request }) => {
    saved.push(await request.json());
    db.asksPaper = false;
    return HttpResponse.json({ settings: [] });
  });
  const client = createMockApiClient([settings, ...createLeaveHandlers(db)]);
  return { db, saved, show: (permissions = HR) => renderScreen(<LeaveAdminPage />, { client, permissions, locale: 'en' }) };
}
const sick = (db: ReturnType<typeof setup>['db']) => db.types.filter((type) => type.code === 'SICK').at(-1)!;
const question = () => screen.findByRole('button', { name: 'Answer the question' });

beforeEach(() => window.history.replaceState(null, '', '/admin/leave'));

describe('the paper of a sick leave', () => {
  it('asked once, with what each answer means; nothing is chosen for them', async () => {
    const api = setup();
    const { user } = api.show();
    await user.click(await question());
    const dialog = await screen.findByRole('dialog');
    for (const radio of within(dialog).getAllByRole('radio')) expect(radio).not.toBeChecked();
    await user.click(within(dialog).getByRole('button', { name: 'Save the answer' }));
    expect(within(dialog).getByText('Choose one.')).toBeVisible();
    await user.click(within(dialog).getByRole('radio', { name: /^With every request/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the answer' }));
    expect(await screen.findByText('From today every sick leave request needs a paper.')).toBeVisible();
    expect(sick(api.db).paper_after_days).toBe(0);
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Answer the question' })).toBeNull());
    expect(api.saved).toEqual([]);
  });

  it('above a number of days', async () => {
    const api = setup();
    const { user } = api.show();
    await user.click(await question());
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: /^Above a number/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the answer' }));
    expect(sick(api.db).paper_after_days).not.toBe(0);
    await user.type(within(dialog).getByRole('textbox'), '2');
    await user.click(within(dialog).getByRole('button', { name: 'Save the answer' }));
    await waitFor(() => expect(sick(api.db).paper_after_days).toBe(2));
  });

  it('no paper: the choice is kept and the leave type does not change', async () => {
    const api = setup();
    const before = api.db.types.length;
    const { user } = api.show();
    await user.click(await question());
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: /^Never; it stays/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the answer' }));
    await waitFor(() => expect(api.saved).toEqual([{ changes: [{ key: 'leave.sick_paper_less_chosen', value: true }] }]));
    expect(api.db.types).toHaveLength(before);
  });

  it('is not asked again, and not of somebody who cannot answer', async () => {
    const first = setup({ asks: false }).show();
    expect((await screen.findAllByText('SICK')).length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: 'Answer the question' })).toBeNull();
    first.unmount();
    setup().show(grantedPermissions([PERMISSION.leaveRead]));
    expect((await screen.findAllByText('SICK')).length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: 'Answer the question' })).toBeNull();
  });
});
