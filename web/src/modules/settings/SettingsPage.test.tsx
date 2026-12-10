import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { allSettings } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { integerInput } from './SettingControl';
import { SettingsPage } from './SettingsPage';
import { changesFor, errorsByKey, weekdaysFrom } from './settingsModel';

function api(overrides: Parameters<typeof fakeApi>[0] = {}) {
  return fakeApi({
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: allSettings() }),
    'PATCH /v1/tenancy/settings': (request) => {
      const changes = (request.body as { changes: Array<{ key: string; value?: unknown }> }).changes;
      const settings = allSettings().map((s) => {
        const change = changes.find((c) => c.key === s.key);
        if (!change) return s;
        const value = change.value ?? s.default_value;
        return { ...s, value, is_default: change.value === null || change.value === undefined };
      });
      return jsonResponse(200, { settings });
    },
    ...overrides,
  });
}

describe('Settings screen', () => {
  it('groups the settings; each has a description and its default', async () => {
    const { client } = api();
    renderScreen(<SettingsPage />, { client, locale: 'en' });
    const tabs = await screen.findByRole('tablist', { name: 'Settings groups' });
    expect(within(tabs).getAllByRole('tab').map((tab) => tab.textContent)).toEqual([
      'General',
      'Dates & display',
      'Working days',
      'Security',
    ]);
    const zone = screen.getByLabelText('Time zone');
    expect(zone).toHaveValue('Asia/Riyadh');
    expect(zone).toHaveAccessibleDescription(/Used for all times and alerts.*Default: Asia\/Riyadh/);
    expect(screen.getByRole('radio', { name: 'العربية' })).toBeChecked();
  });

  it('marks a setting that differs from the default and offers to restore it', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Working days' }));
    const hours = screen.getByLabelText('Weekly working hours');
    expect(hours).toHaveValue('40'); // text + numeric keyboard (Arabic-Indic digits converted)
    expect(hours).toHaveAccessibleDescription(/Default: 48/);
    expect(screen.getByText('Changed')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Restore default: Weekly working hours' }));
    expect(hours).toHaveValue('48');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'work.weekly_hours', value: null }],
    });
  });

  it('weekend chips follow the week start and toggle with aria-pressed', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Working days' }));
    const group = screen.getByRole('group', { name: 'Weekend days' });
    const chips = within(group).getAllByRole('button');
    // Week starts on Sunday (7) → Sunday first.
    expect(chips.map((c) => c.textContent)).toEqual([
      'Sunday',
      'Monday',
      'Tuesday',
      'Wednesday',
      'Thursday',
      'Friday',
      'Saturday',
    ]);
    expect(within(group).getByRole('button', { name: 'Friday' })).toHaveAttribute('aria-pressed', 'true');
    await user.click(within(group).getByRole('button', { name: 'Saturday' }));
    expect(within(group).getByRole('button', { name: 'Saturday' })).toHaveAttribute('aria-pressed', 'false');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'work.weekend_days', value: [5] }],
    });
  });

  it('security changes need a confirmation; Cancel sends nothing', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Security' }));
    await user.click(screen.getByRole('radio', { name: 'All users' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));

    const dialog = await screen.findByRole('dialog', { name: 'Change security settings?' });
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(requests.some((r) => r.method === 'PATCH')).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Save changes', hidden: true }));
    await user.click(await screen.findByRole('button', { name: 'Save security settings' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'security.mfa_policy', value: 'ALL_USERS' }],
    });
  });

  it('shows a server field error under the right setting and keeps the value', async () => {
    const { client } = api({
      'PATCH /v1/tenancy/settings': () =>
        errorResponse(400, 'VALIDATION_FAILED', [{ field: 'changes[0].value', code: 'OUT_OF_RANGE' }]),
    });
    const { user } = renderScreen(<SettingsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Working days' }));
    const hours = screen.getByLabelText('Weekly working hours');
    await user.clear(hours);
    await user.type(hours, '60');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => expect(hours).toHaveAttribute('aria-invalid', 'true'));
    expect(hours).toHaveAccessibleDescription(/outside the allowed range/);
    expect(hours).toHaveValue('60');
    expect(screen.getByRole('alert')).toHaveTextContent('Not saved');
  });

  it('discard drops the group draft', async () => {
    const { client } = api();
    const { user } = renderScreen(<SettingsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Dates & display' }));
    await user.click(screen.getByRole('radio', { name: 'Hijri first' }));
    expect(screen.getByText('You have unsaved changes in this group.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(screen.getByRole('radio', { name: 'Both' })).toBeChecked();
    expect(screen.queryByText('You have unsaved changes in this group.')).not.toBeInTheDocument();
  });

  it('read-only users see disabled controls and a note', async () => {
    const { client } = api();
    renderScreen(<SettingsPage />, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.settingsRead]) });
    expect(await screen.findByLabelText('Time zone')).toBeDisabled();
    expect(screen.getByText('You can view settings only. The account owner can change them.')).toBeInTheDocument();
  });

  it('shows denied on 403 and error with retry on 503', async () => {
    const denied = api({ 'GET /v1/tenancy/settings': () => errorResponse(403, 'FORBIDDEN') });
    const first = renderScreen(<SettingsPage />, { client: denied.client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
    expect(screen.queryByRole('tablist')).not.toBeInTheDocument();
    first.unmount();

    const down = api({ 'GET /v1/tenancy/settings': () => errorResponse(503, 'SERVICE_UNAVAILABLE') });
    renderScreen(<SettingsPage />, { client: down.client, locale: 'en' });
    expect(await screen.findByRole('alert')).toHaveTextContent('temporarily unavailable');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('renders Arabic labels in RTL', async () => {
    const { client } = api();
    renderScreen(<SettingsPage />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'الإعدادات' })).toBeInTheDocument();
    // Time zones read as Arabic city names, with the IANA code alongside.
    const zone = screen.getByLabelText('المنطقة الزمنية');
    expect(within(zone).getByRole('option', { name: 'الرياض (Asia/Riyadh)' })).toBeInTheDocument();    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });
});

describe('integer setting input', () => {
  it('converts Arabic-Indic digits to a number; other text is kept for the server to reject (QA #187 F5)', () => {
    expect(integerInput('٤٠')).toBe(40);
    expect(integerInput(' ۴۵ ')).toBe(45);
    expect(integerInput('40')).toBe(40);
    expect(integerInput('')).toBe('');
    expect(integerInput('4.5')).toBe('4.5');
  });
});

describe('settings model', () => {
  it('only real changes are sent', () => {
    const settings = allSettings();
    expect(changesFor(settings, { 'general.timezone': { value: 'Asia/Riyadh' } })).toEqual([]);
    expect(changesFor(settings, { 'general.timezone': { value: null } })).toEqual([]); // already default
    expect(changesFor(settings, { 'work.weekly_hours': { value: null } })).toEqual([
      { key: 'work.weekly_hours', value: null },
    ]);
  });

  it('maps changes[i] errors back to keys', () => {
    const changes = [{ key: 'a', value: 1 }, { key: 'b', value: 2 }];
    expect(errorsByKey([{ field: 'changes[1].value', code: 'INCONSISTENT' }, { field: 'x', code: 'Y' }], changes)).toEqual({
      b: 'INCONSISTENT',
    });
  });

  it('orders weekdays from the week start', () => {
    expect(weekdaysFrom(1)).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(weekdaysFrom(6)).toEqual([6, 7, 1, 2, 3, 4, 5]);
    expect(weekdaysFrom(99)[0]).toBe(7);
  });
});
