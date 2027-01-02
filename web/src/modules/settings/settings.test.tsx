import type { Schemas } from '@datropix/api-client';
import { adminResources } from '@datropix/i18n/admin';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { mayListRoute, ROUTE_PERMISSIONS } from '@/app/routePermissions';
import { allSettings, loanSettings, auditEvent, fields, setting } from '@/test/adminFixtures';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { integerInput } from './SettingControl';
import { historyRows } from './SettingsHistory';
import { SettingsHubPage } from './SettingsHubPage';
import { SectionLinks } from './settingsUi';
import { SettingsRoutePage } from './SettingsRoutePage';
import { SettingsSectionPage } from './SettingsSectionPage';
import { percentOf } from './eosRulesText';
import { EosRulesPage, GosiRatesPage } from './SettingsViewPages';
import {
  changesFor,
  errorsByKey,
  i18nKeyOf,
  ramadanProblems,
  ramadanRows,
  ramadanValue,
  weekdaysFrom,
} from './settingsModel';
import { buildIndex, normalize, search } from './settingsSearch';
import { HUB_MENU_CODES, SECTIONS, sectionBySlug, sectionOfGroup } from './settingsSections';

type SettingView = Schemas['SettingView'];
type HubSection = Schemas['HubSection'];

function patchedSettings(base: SettingView[], changes: Array<{ key: string; value?: unknown }>): SettingView[] {
  return base.map((s) => {
    const change = changes.find((c) => c.key === s.key);
    if (!change) return s;
    const value = change.value ?? s.default_value;
    return { ...s, value, is_default: change.value === null || change.value === undefined };
  });
}

const LEAVE_TYPES = [
  { code: 'ANNUAL', name_ar: 'إجازة سنوية', name_en: 'Annual leave' },
  { code: 'UNPAID', name_ar: 'إجازة بدون أجر', name_en: 'Unpaid leave' },
];

function api(overrides: Parameters<typeof fakeApi>[0] = {}, settings: SettingView[] = allSettings()) {
  return fakeApi({
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings }),
    'GET /v1/leave/types': () => jsonResponse(200, { items: LEAVE_TYPES }),
    'PATCH /v1/tenancy/settings': (request) => {
      const changes = (request.body as { changes: Array<{ key: string; value?: unknown }> }).changes;
      return jsonResponse(200, { settings: patchedSettings(settings, changes) });
    },
    ...overrides,
  });
}

const def = (slug: string) => {
  const found = sectionBySlug(slug);
  if (!found) throw new Error(slug);
  return found;
};

function hubSection(section: HubSection['section'], extra: Partial<HubSection> = {}): HubSection {
  return {
    section,
    can_change: true,
    changed_count: null,
    last_changed_at: null,
    last_changed_by: null,
    list_count: null,
    ...extra,
  };
}

afterEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
});

describe('section page (spec 08 §2.2)', () => {
  it('shows its keys with default, "changed", "affects" and the last change (name + date)', async () => {
    const settings = allSettings().map((s) =>
      s.key === 'work.weekly_hours'
        ? {
            ...s,
            changed_at: '2026-12-03T07:00:00Z',
            changed_by: { membership_id: '11111111-1111-4111-8111-111111111111', display_name_ar: 'سارة', display_name_en: 'Sara' },
          }
        : s,
    );
    const { client } = api({}, settings);
    renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    const hours = await screen.findByLabelText('Weekly working hours');
    expect(hours).toHaveValue('40');
    expect(hours).toHaveAccessibleDescription(/Default: 48/);
    expect(hours).toHaveAccessibleDescription(/Affects: overtime and hourly wage calculations/);
    expect(hours).toHaveAccessibleDescription(/Last changed: .* · Sara/);
    expect(screen.getByRole('heading', { level: 1, name: 'Work week and calendar' })).toBeInTheDocument();
    // Only this section's keys.
    expect(screen.queryByLabelText('Time zone')).not.toBeInTheDocument();
    expect(screen.getByText('Changed by people with: Change company settings')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Public holidays' })).toHaveAttribute('href', '/admin/leave?tab=holidays');
  });

  it('asks before a link of the app leaves with a change that is not saved', async () => {
    const { client } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    const hours = await screen.findByLabelText('Weekly working hours');
    await user.clear(hours);
    await user.type(hours, '45');
    await user.click(screen.getByRole('link', { name: 'Public holidays' }));
    const question = await screen.findByRole('dialog', { name: 'You have unsaved changes' });
    await user.click(within(question).getByRole('button', { name: 'Stay on the page' }));
    expect(hours).toHaveValue('45');
  });

  it('reviews every change before → after, then saves all at once', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    const group = await screen.findByRole('group', { name: 'Weekend days' });
    // Week starts on Sunday (7) → Sunday first.
    expect(within(group).getAllByRole('button').map((c) => c.textContent)).toEqual([
      'Sunday',
      'Monday',
      'Tuesday',
      'Wednesday',
      'Thursday',
      'Friday',
      'Saturday',
    ]);
    await user.click(within(group).getByRole('button', { name: 'Saturday' }));
    await user.click(screen.getByRole('button', { name: 'Restore default: Weekly working hours' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));

    const dialog = await screen.findByRole('dialog', { name: 'Review changes' });
    expect(within(dialog).getByText('Weekend days: Friday, Saturday (default) → Friday')).toBeInTheDocument();
    expect(within(dialog).getByText('Weekly working hours: 40 → 48 (default)')).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    expect(requests.some((r) => r.method === 'PATCH')).toBe(false);
    await user.click(within(dialog).getByRole('button', { name: 'Save 2 changes' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [
        { key: 'work.weekend_days', value: [5] },
        { key: 'work.weekly_hours', value: null },
      ],
    });
  });

  it('security changes say they raise a security alert; Cancel sends nothing', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('security')} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('radio', { name: 'All users' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog', { name: 'Review changes' });
    expect(within(dialog).getByText(/raise a security alert/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(requests.some((r) => r.method === 'PATCH')).toBe(false);
  });

  it('shows a server field error under the right setting and keeps the value', async () => {
    const { client } = api({
      'PATCH /v1/tenancy/settings': () =>
        errorResponse(400, 'VALIDATION_FAILED', [{ field: 'changes[0].value', code: 'OUT_OF_RANGE' }]),
    });
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    const hours = await screen.findByLabelText('Weekly working hours');
    await user.clear(hours);
    await user.type(hours, '60');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(await screen.findByRole('button', { name: 'Save 1 change' }));
    await waitFor(() => expect(hours).toHaveAttribute('aria-invalid', 'true'));
    expect(hours).toHaveAccessibleDescription(/outside the allowed range/);
    expect(hours).toHaveValue('60');
    expect(screen.getByRole('alert')).toHaveTextContent('Not saved');
  });

  it('discard drops the drafts', async () => {
    const { client } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('general')} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('radio', { name: 'Hijri first' }));
    expect(screen.getByText('You have unsaved changes in this section.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(screen.getByRole('radio', { name: 'Both' })).toBeChecked();
  });

  it('read-only when the caller may not change the keys: values as text, the needed permission named (u380-1)', async () => {
    const settings = allSettings().map((s) => ({ ...s, can_change: false }));
    const { client } = api({}, settings);
    renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const grace = await screen.findByRole('group', { name: 'Grace minutes per month' });
    expect(within(grace).queryByRole('textbox')).not.toBeInTheDocument();
    expect(within(grace).getByText('0')).toBeInTheDocument();
    const late = screen.getByRole('group', { name: 'Late deduction' });
    expect(within(late).queryByRole('radio')).not.toBeInTheDocument();
    expect(within(late).getByText('Do not deduct')).toBeInTheDocument();
    // The roster notice is an attendance rule now (q377-10).
    expect(within(screen.getByRole('group', { name: 'Notify employees when a roster is published' })).getByText('On')).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.getByText('View only. Changing needs the "Manage shifts" permission.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Save changes' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Restore default/ })).not.toBeInTheDocument();
  });

  it('arriving from search on a read-only setting focuses its box (u380-2)', async () => {
    window.history.replaceState(null, '', '/admin/settings/attendance?focus=payroll.late_allowance_minutes');
    const settings = allSettings().map((s) => ({ ...s, can_change: false }));
    const { client } = api({}, settings);
    renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const box = await screen.findByRole('group', { name: 'Grace minutes per month' });
    await waitFor(() => expect(box).toHaveFocus());
  });

  it('the attendance rules link to special cases (q377-9)', async () => {
    const { client } = api();
    renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    expect(await screen.findByRole('link', { name: 'Special cases' })).toHaveAttribute('href', '/admin/time/special-cases');
  });

  it('the rules of the monthly sheet: "Not set" is its own choice, rounding is a number, the closing day is a list', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const early = await screen.findByRole('group', { name: 'Early leave deduction' });
    expect(within(early).getByRole('radio', { name: 'Not set' })).toBeChecked();
    await user.click(within(early).getByRole('radio', { name: 'No deduction' }));
    await user.click(within(screen.getByRole('group', { name: 'Round late minutes down' })).getByRole('radio', { name: '10 minutes' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Closing day of the sheet' }), 'Day 25');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByText(/Verify the legal basis/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save 3 changes' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PATCH')).toBe(true));
    const { changes } = requests.find((request) => request.method === 'PATCH')!.body as { changes: Array<{ key: string; value: unknown }> };
    expect(Object.fromEntries(changes.map((change) => [change.key, change.value]))).toEqual({
      'payroll.early_leave_deduction': 'NONE',
      'time.late_rounding_minutes': 10,
      'time.sheet_close_day': '25',
    });
  });

  it('where payroll takes attendance from: the three choices on one example, the upgrade, and what a change does to the runs (T-0149)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const group = await screen.findByRole('group', { name: 'Where does payroll take attendance from?' });
    const table = await within(group).findByRole('table', { name: 'What the same employee is paid with each choice' }, { timeout: 10_000 });
    expect(within(table).getAllByRole('row').slice(1).map((row) => row.textContent)).toEqual([
      expect.stringMatching(/^The confirmed sheet only.*Not deducted.*Paid by itself: 70\.83.*6,070\.83$/),
      expect.stringMatching(/^Attendance at calculation time.*200\.00 deducted.*5,800\.00$/),
      expect.stringMatching(/^Attendance does not affect pay.*6,000\.00$/),
    ]);
    expect(within(group).getByText('What changed for a company that already runs payroll here?')).toBeInTheDocument();
    expect(screen.queryByText(/does not apply this yet|does not follow this yet/)).toBeNull();
    await user.click(within(group).getByRole('radio', { name: 'Attendance at calculation time' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/a calculated run that was not sent must be calculated again/)).toBeInTheDocument();
    expect(dialog.queryByText(/no run can be sent for approval before/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Save 1 change' }));
    await waitFor(() =>
      expect(requests.find((request) => request.method === 'PATCH')?.body).toEqual({ changes: [{ key: 'payroll.attendance_source', value: 'LIVE' }] }),
    );
  });

  it('the balance year: the first day shows only for a company day, the cap only for "carry up to" (T-0252 S3)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    const year = await screen.findByRole('group', { name: 'Annual leave balance year' });
    expect(within(year).getByRole('radio', { name: "From each employee's hire date" })).toBeChecked();
    expect(screen.queryByRole('group', { name: 'First day of the balance year' })).toBeNull();
    // The cap follows the year-end rule it belongs to.
    const yearEnd = screen.getByRole('group', { name: 'The balance at the end of the balance year' });
    expect(within(yearEnd).getByRole('radio', { name: 'Carry up to the cap, the rest lapses' })).toBeChecked();
    expect(screen.getByRole('textbox', { name: 'Annual leave carried over (max days)' })).toBeInTheDocument();

    await user.click(within(year).getByRole('radio', { name: 'From a day the company sets' }));
    const start = screen.getByRole('group', { name: 'First day of the balance year' });
    expect(within(start).getByRole('combobox', { name: 'Month' })).toHaveValue('1');
    await user.selectOptions(within(start).getByRole('combobox', { name: 'Day' }), '31');
    // February stops at 28 so the day exists every year: the day is brought within the month.
    await user.selectOptions(within(start).getByRole('combobox', { name: 'Month' }), 'February');
    expect(within(start).getByRole('combobox', { name: 'Day' })).toHaveValue('28');
    expect(within(start).getAllByRole('option').filter((option) => /^\d+$/.test(option.textContent ?? ''))).toHaveLength(28);
    await user.selectOptions(within(start).getByRole('combobox', { name: 'Month' }), 'July');
    await user.selectOptions(within(start).getByRole('combobox', { name: 'Day' }), '1');
    await user.click(within(yearEnd).getByRole('radio', { name: 'Carry the whole balance' }));
    expect(screen.queryByRole('textbox', { name: 'Annual leave carried over (max days)' })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog', { name: 'Review changes' });
    expect(within(dialog).getByText('First day of the balance year: 1 January (default) → 1 July')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save 3 changes' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PATCH')).toBe(true));
    const { changes } = requests.find((request) => request.method === 'PATCH')!.body as { changes: Array<{ key: string; value: unknown }> };
    expect(Object.fromEntries(changes.map((change) => [change.key, change.value]))).toEqual({
      'leave.balance_year': 'CUSTOM',
      'leave.balance_year_start': '07-01',
      'leave.annual_year_end': 'CARRY_ALL',
    });
  });

  it('the leave request window: no limit or a number of days, and who may pass it (T-0254 S1, d700-3)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    const past = await screen.findByRole('group', { name: 'Earliest start of a leave request' });
    expect(within(past).getByRole('radio', { name: 'No limit' })).toBeChecked();
    expect(within(past).queryByRole('textbox')).toBeNull();
    // Nobody passes the window without the right, said where the window is set.
    expect(
      within(past).getByText(/^Nobody can pass this window unless their role holds “Request leave for an employee outside the allowed date window, with a reason”\. .+ at least one role holds this right before leave outside it needs recording\.$/),
    ).toBeInTheDocument();

    await user.click(within(past).getByRole('radio', { name: 'A number of days' }));
    const days = within(past).getByRole('textbox', { name: 'Number of days' });
    await user.type(days, '0');
    expect(within(past).getByText('Not before the day of the request')).toBeInTheDocument();
    await user.clear(days);
    await user.type(days, '3');
    expect(within(past).getByText('Up to 3 days before the day of the request')).toBeInTheDocument();
    const future = screen.getByRole('group', { name: 'Latest start of a leave request' });
    await user.click(within(future).getByRole('radio', { name: 'A number of days' }));
    await user.type(within(future).getByRole('textbox', { name: 'Number of days' }), '1');
    expect(within(future).getByText('Up to 1 day after the day of the request')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog', { name: 'Review changes' });
    expect(within(dialog).getByText('Earliest start of a leave request: No limit (default) → Up to 3 days before the day of the request')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save 2 changes' }));
    await waitFor(() =>
      expect(requests.find((request) => request.method === 'PATCH')?.body).toEqual({
        changes: [
          { key: 'leave.request_max_past_days', value: 3 },
          { key: 'leave.request_max_future_days', value: 1 },
        ],
      }),
    );
  });

  it('the company ticks the leave types that need a confirmed return; off hides the choice (T-0153)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    const types = await screen.findByRole('group', { name: 'Leave types that need a confirmed return' });
    expect(await within(types).findByRole('checkbox', { name: 'Annual leave' })).toBeChecked();
    expect(within(types).getByText('Default: Annual leave')).toBeInTheDocument();
    await user.click(within(types).getByRole('checkbox', { name: 'Unpaid leave' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const review = await screen.findByRole('dialog');
    expect(within(review).getByText(/Annual leave.*Annual leave, Unpaid leave/)).toBeInTheDocument();
    await user.click(within(review).getByRole('button', { name: /^Save/ }));
    await waitFor(() => expect(requests.find((request) => request.method === 'PATCH')?.body).toEqual({ changes: [{ key: 'leave.return_confirmation_types', value: ['ANNUAL', 'UNPAID'] }] }));
    await user.click(screen.getByRole('checkbox', { name: 'Ask for a confirmed return from leave' }));
    expect(screen.queryByRole('group', { name: 'Leave types that need a confirmed return' })).not.toBeInTheDocument();
  });

  it('without the names of the leave types the choice is not offered', async () => {
    const { client } = api({ 'GET /v1/leave/types': () => errorResponse(500, 'INTERNAL') });
    renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    expect(await screen.findByText(/The leave types could not be loaded/)).toBeInTheDocument();
  });

  it('the leave request window in Arabic, and a refused value is said under it', async () => {
    const { client } = api({
      'PATCH /v1/tenancy/settings': () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'changes[0].value', code: 'OUT_OF_RANGE' }]),
    });
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client });
    const future = await screen.findByRole('group', { name: 'أبعد بداية لطلب الإجازة' });
    await user.click(within(future).getByRole('radio', { name: 'عدد أيام محدد' }));
    // u708-13: the value is said with the plural form its number takes.
    const days = within(future).getByRole('textbox', { name: 'عدد الأيام' });
    for (const [typed, said] of [
      ['2', 'حتى يومين بعد يوم الطلب'],
      ['5', 'حتى 5 أيام بعد يوم الطلب'],
      ['30', 'حتى 30 يومًا بعد يوم الطلب'],
    ] as const) {
      await user.clear(days);
      await user.type(days, typed);
      expect(within(future).getByText(said)).toBeInTheDocument();
    }
    await user.clear(days);
    await user.type(days, '4000');
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حفظ/ }));
    expect(await within(future).findByText('العدد عدد صحيح من 0 إلى 3650، أو «بلا حد».')).toBeInTheDocument();
  });

  it.each([
    [
      'ar',
      'إجازة نصف يوم',
      'حفظ التغييرات',
      /^حفظ/,
      'لا يمكن تفعيل إجازة نصف اليوم الآن. الحضور والرواتب لا يقرآن نصف اليوم بعد، فسيُحسب النصف الآخر من اليوم إجازة أيضًا. يمكن تفعيلها بعد تحديث الحضور.',
    ],
    [
      'en',
      'Half-day leave',
      'Save changes',
      'Save 1 change',
      'Half-day leave cannot be switched on yet. Attendance and payroll do not read half days yet, so the other half of the day would count as leave too. It can be switched on after the attendance update.',
    ],
  ] as const)('half-day leave cannot be switched on before attendance reads it, and the reason is said under it (T-0253, %s)', async (locale, label, save, confirm, sentence) => {
    // The mock server's own answer (as tenancy while `HALF_DAY_ATTENDANCE_READY` is false): 400 `changes[0].value` HALF_DAY_NEEDS_S2.
    const sent: unknown[] = [];
    const client = createMockApiClient([
      http.patch('*/v1/tenancy/settings', async ({ request }) => {
        sent.push(await request.clone().json());
      }),
      ...createSettingsHandlers(),
    ]);
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale });
    const box = await screen.findByRole('checkbox', { name: label });
    expect(box).not.toBeChecked();
    await user.click(box);
    await user.click(screen.getByRole('button', { name: save }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: confirm }));
    expect(await screen.findByText(sentence)).toBeInTheDocument();
    expect(sent).toEqual([{ changes: [{ key: 'leave.half_day_enabled', value: true }] }]);
    expect(box).toHaveAccessibleDescription(new RegExp(sentence.slice(0, 30)));
    // Nothing was saved: the company still takes whole days only.
    const read = await client.GET('/v1/tenancy/settings');
    expect(read.data?.settings.find((one) => one.key === 'leave.half_day_enabled')?.value).toBe(false);
  });

  it('a first day typed for a company day is not sent once the company day is given up (T-0252 S3)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    const year = await screen.findByRole('group', { name: 'Annual leave balance year' });
    await user.click(within(year).getByRole('radio', { name: 'From a day the company sets' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Month' }), 'July');
    await user.click(within(year).getByRole('radio', { name: 'Calendar year (from 1 January)' }));
    expect(screen.queryByRole('group', { name: 'First day of the balance year' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Save 1 change' }));
    await waitFor(() =>
      expect(requests.find((request) => request.method === 'PATCH')?.body).toEqual({ changes: [{ key: 'leave.balance_year', value: 'CALENDAR' }] }),
    );
  });

  it('the short absence limit says what each choice does, and 0 is no limit (T-0207)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const limit = await screen.findByRole('textbox', { name: 'Monthly limit of short absence, in minutes' });
    expect(limit).toHaveValue('0');
    expect(screen.getByText('No limit')).toBeInTheDocument();
    const over = screen.getByRole('group', { name: 'Above the short absence limit' });
    expect(within(over).getByRole('radio', { name: /^Warn: the request is sent/ })).toBeChecked();
    await user.clear(limit);
    await user.type(limit, '240');
    expect(screen.getByText('240 minutes (4:00 in hours and minutes)')).toBeInTheDocument();
    await user.click(within(over).getByRole('radio', { name: /^Stop: / }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Save 2 changes' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PATCH')).toBe(true));
    const { changes } = requests.find((request) => request.method === 'PATCH')!.body as { changes: Array<{ key: string; value: unknown }> };
    expect(Object.fromEntries(changes.map((change) => [change.key, change.value]))).toEqual({
      'time.short_absence_month_minutes': 240,
      'time.short_absence_over_limit': 'STOP',
    });
  });

  it('the four punch reminders: 0 reads as off, the minutes read in words, each says whether the employee may mute it (T-0265)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client });
    const start = await screen.findByLabelText('تذكير قبل بداية الدوام (دقيقة)');
    const box = (field: HTMLElement) => within(field.closest('[data-setting]') as HTMLElement);
    expect(start).toHaveValue('0');
    expect(box(start).getByText('متوقف')).toBeInTheDocument();
    expect(start).toHaveAccessibleDescription(/يستطيع الموظف إيقافه لنفسه/);
    expect(screen.getByLabelText('تذكير قبل احتساب التأخير (دقيقة)')).toHaveAccessibleDescription(/لا يستطيع الموظف إيقافه لنفسه/);
    expect(screen.getByLabelText('تذكير قبل نهاية الدوام (دقيقة)')).toHaveValue('0');
    const end = screen.getByLabelText('تذكير بعد نهاية الدوام لمن لم يسجّل انصرافه (دقيقة)');
    await user.clear(start);
    await user.type(start, '١٥');
    expect(box(start).getByText('قبل 15 دقيقة')).toBeInTheDocument();
    await user.clear(end);
    await user.type(end, '5');
    expect(box(end).getByText('بعد 5 دقائق')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حفظ/ }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PATCH')).toBe(true));
    const { changes } = requests.find((request) => request.method === 'PATCH')!.body as { changes: Array<{ key: string; value: unknown }> };
    expect(Object.fromEntries(changes.map((change) => [change.key, change.value]))).toEqual({
      'time.punch_reminder.before_start_minutes': 15,
      'time.punch_reminder.after_end_minutes': 5,
    });
  });

  it('asks to check the legal basis before a deduction from pay is turned on (T-0149)', async () => {
    const { client } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    const short = await screen.findByRole('group', { name: 'Short hours deduction' });
    await user.click(within(short).getByRole('radio', { name: 'The wage of the minutes' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    expect(within(await screen.findByRole('dialog')).getByText(/Verify the legal basis at the official source/)).toBeInTheDocument();
  });

  it('a deep link to a section the caller may not read shows the denied pattern only (u380-4)', async () => {
    const settings = allSettings().filter((s) => s.group === 'LEAVE');
    const { client } = api({}, settings);
    renderScreen(<SettingsSectionPage def={def('security')} />, {
      client,
      locale: 'en',
      permissions: grantedPermissions(['leave.type.manage']),
    });
    expect(await screen.findByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
    expect(screen.queryByText(/Changed by people with/)).not.toBeInTheDocument();
    expect(screen.queryByText(/no settings of its own yet/)).not.toBeInTheDocument();
  });

  it('Ramadan dates: add, edit and delete ranges; the Hijri year is shown; saved as from/to strings (q377-12)', async () => {
    const settings = allSettings().map((s) =>
      s.key === 'work.ramadan_ranges' ? { ...s, value: ['2026-02-18/2026-03-19'], is_default: false } : s,
    );
    const { client, requests } = api({}, settings);
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    const group = await screen.findByRole('group', { name: 'Ramadan dates' });
    const table = within(group).getByRole('table', { name: 'Ramadan dates per year' });
    expect(within(table).getByRole('rowheader', { name: '1447 AH' })).toBeInTheDocument();

    await user.click(within(group).getByRole('button', { name: 'Add year' }));
    // A new row has no year until its start date is set.
    expect(within(group).getByText('Enter the start and end date.')).toBeInTheDocument();
    fireEvent.change(within(group).getByLabelText('Start of Ramadan —'), { target: { value: '2027-02-08' } });
    fireEvent.change(within(group).getByLabelText('End of Ramadan 1448 AH'), { target: { value: '2027-02-01' } });
    expect(within(group).getByText('The end date is before the start date.')).toBeInTheDocument();
    fireEvent.change(within(group).getByLabelText('End of Ramadan 1448 AH'), { target: { value: '2027-03-09' } });
    expect(within(group).queryByText('The end date is before the start date.')).not.toBeInTheDocument();

    await user.click(within(group).getByRole('button', { name: 'Delete Ramadan dates 1447 AH' }));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(await screen.findByRole('button', { name: 'Save 1 change' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'work.ramadan_ranges', value: ['2027-02-08/2027-03-09'] }],
    });
  });

  it('a section without keys of its own explains it and shows its lists', async () => {
    const { client } = api({}, allSettings().filter(({ group }) => group !== 'PAYROLL'));
    renderScreen(<SettingsSectionPage def={def('payroll')} />, { client, locale: 'en' });
    expect(await screen.findByText(/no settings of its own yet/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'GOSI rates' })).toHaveAttribute('href', '/admin/settings/social-insurance');
  });

  it('the exemption from paying through a bank: a number and a day, empty until they are recorded (T-0229)', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<SettingsSectionPage def={def('payroll')} />, { client, locale: 'en' });
    await user.type(await screen.findByLabelText('Number of the exemption from paying wages through a bank'), 'M-1');
    fireEvent.change(screen.getByLabelText('Date of the exemption'), { target: { value: '2026-12-01' } });
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(await screen.findByRole('button', { name: 'Save 2 changes' }));
    await screen.findByText('Settings saved.');
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'payroll.cash_exemption_reference', value: 'M-1' }, { key: 'payroll.cash_exemption_date', value: '2026-12-01' }],
    });
  });

  describe('the overtime hour (T-0218)', () => {
    const KEY = 'payroll.overtime_day_hours';
    const overtime = (value: string, can_change = true): SettingView => ({
      key: KEY,
      group: 'PAYROLL',
      value_type: 'STRING',
      value,
      default_value: 'EIGHT_OR_CONTRACT',
      is_default: value === 'EIGHT_OR_CONTRACT',
      can_change,
      changed_at: null,
      changed_by: null,
    });
    const open = (setting: SettingView, locale: 'ar' | 'en' = 'en') => {
      const { client, requests } = api({}, [setting]);
      return { requests, ...renderScreen(<SettingsSectionPage def={def('payroll')} />, { client, locale }) };
    };
    const lawyer = /No labour lawyer has confirmed yet/;

    it('both choices with one example; the contract\'s day warns, and saving says what happens to the runs', async () => {
      const { user, requests } = open(overtime('EIGHT_OR_CONTRACT'));
      const group = await screen.findByRole('group', { name: 'Hours in a day for the overtime rate' });
      const rows = within(group).getAllByRole('row').slice(1).map((row) => row.textContent);
      expect(rows).toEqual([expect.stringMatching(/8 hours.*SAR 190\.42$/), expect.stringMatching(/9\.6 hours.*SAR 158\.68$/)]);
      expect(screen.queryByText(lawyer)).toBeNull();
      await user.click(within(group).getByRole('radio', { name: "The contract's day as it is" }));
      expect(within(group).getByText(lawyer)).toBeVisible();

      await user.click(screen.getByRole('button', { name: 'Save changes' }));
      const dialog = within(await screen.findByRole('dialog'));
      expect(dialog.getByText(lawyer)).toBeVisible();
      expect(dialog.getByText('A calculated run must be calculated again before it is sent for approval.')).toBeVisible();
      expect(dialog.getByText('A locked run keeps its figures.')).toBeVisible();
      expect(requests.some((request) => request.method === 'PATCH')).toBe(false);
      await user.click(dialog.getByRole('button', { name: 'Save 1 change' }));
      await waitFor(() => expect(requests.find((request) => request.method === 'PATCH')?.body).toEqual({ changes: [{ key: KEY, value: 'CONTRACT' }] }));
    });

    it('back to 8 hours: no lawyer, but the runs are named too', async () => {
      const { user } = open(overtime('CONTRACT'));
      await user.click(await screen.findByRole('radio', { name: /^8 hours, or/ }));
      expect(screen.queryByText(lawyer)).toBeNull();
      await user.click(screen.getByRole('button', { name: 'Save changes' }));
      const dialog = within(await screen.findByRole('dialog'));
      expect(dialog.getByText('A locked run keeps its figures.')).toBeVisible();
      expect(dialog.queryByText(lawyer)).toBeNull();
    });

    it('who may only read sees the choice and the example, and nothing to press; in Arabic', async () => {
      open(overtime('CONTRACT', false), 'ar');
      const group = await screen.findByRole('group', { name: 'ساعات اليوم عند حساب أجر الساعة الإضافية' });
      expect(within(group).getByText(/لم يؤكد محامٍ عمالي بعد/)).toBeVisible();
      expect(within(group).getByText('190.42 ريالًا')).toBeVisible();
      expect(screen.queryByRole('radio')).toBeNull();
    });
  });

  it('arriving from search focuses the setting control', async () => {
    window.history.replaceState(null, '', '/admin/settings/leave?focus=leave.annual_carry_over_max_days');
    const { client } = api();
    renderScreen(<SettingsSectionPage def={def('leave')} />, { client, locale: 'en' });
    const field = await screen.findByLabelText('Annual leave carried over (max days)');
    await waitFor(() => expect(field).toHaveFocus());
  });

  it('the history drawer lists only this section\'s changes, newest first', async () => {
    const events = [
      auditEvent({
        id: 'e1',
        action: 'tenancy.setting.update',
        entity_type: 'tenant_setting',
        before: fields({ 'work.weekly_hours': 48 }),
        after: fields({ 'work.weekly_hours': 40 }),
      }),
      auditEvent({
        id: 'e2',
        action: 'tenancy.setting.update',
        entity_type: 'tenant_setting',
        before: fields({ 'general.timezone': 'Asia/Riyadh' }),
        after: fields({ 'general.timezone': 'Asia/Dubai' }),
      }),
    ];
    const { client, requests } = api({
      'GET /v1/audit/events': () => jsonResponse(200, { items: events, page: { next_cursor: null } }),
    });
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Change history' }));
    const drawer = await screen.findByRole('dialog', { name: 'Change history' });
    expect(await within(drawer).findByText('48 → 40')).toBeInTheDocument();
    expect(within(drawer).queryByText(/Asia\/Dubai/)).not.toBeInTheDocument();
    expect(requests.find((r) => r.path === '/v1/audit/events')?.query.get('entity_type')).toBe('tenant_setting');
  });

  it('a failed «Show older changes» is said, the rows already shown stay (u380-6)', async () => {
    const first = auditEvent({
      id: 'e1',
      action: 'tenancy.setting.update',
      entity_type: 'tenant_setting',
      before: fields({ 'work.weekly_hours': 48 }),
      after: fields({ 'work.weekly_hours': 40 }),
    });
    const { client } = api({
      'GET /v1/audit/events': (request) =>
        request.query.get('cursor')
          ? errorResponse(503, 'SERVICE_UNAVAILABLE')
          : jsonResponse(200, { items: [first], page: { next_cursor: 'c1' } }),
    });
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Change history' }));
    const drawer = await screen.findByRole('dialog', { name: 'Change history' });
    await user.click(await within(drawer).findByRole('button', { name: 'Show older changes' }));
    expect(await within(drawer).findByRole('alert')).toBeInTheDocument();
    expect(within(drawer).getByText('48 → 40')).toBeInTheDocument();
  });

  it('the history drawer says when the audit log may not be read', async () => {
    const { client } = api({ 'GET /v1/audit/events': () => errorResponse(403, 'FORBIDDEN') });
    const { user } = renderScreen(<SettingsSectionPage def={def('calendar')} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Change history' }));
    expect(await screen.findByText(/needs the "View audit log" permission/)).toBeInTheDocument();
  });

  it('shows denied on 403 and error with retry on 503', async () => {
    const denied = api({ 'GET /v1/tenancy/settings': () => errorResponse(403, 'FORBIDDEN') });
    const first = renderScreen(<SettingsSectionPage def={def('general')} />, { client: denied.client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
    first.unmount();
    const down = api({ 'GET /v1/tenancy/settings': () => errorResponse(503, 'SERVICE_UNAVAILABLE') });
    renderScreen(<SettingsSectionPage def={def('general')} />, { client: down.client, locale: 'en' });
    expect(await screen.findByRole('alert')).toHaveTextContent('temporarily unavailable');
  });

  it('renders Arabic in RTL with the breadcrumb back to the hub', async () => {
    const { client } = api();
    renderScreen(<SettingsSectionPage def={def('general')} />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'عام والتاريخ' })).toBeInTheDocument();
    const crumbs = screen.getByRole('navigation', { name: 'مسار التنقل' });
    expect(within(crumbs).getByRole('link', { name: 'الإعدادات' })).toHaveAttribute('href', '/admin/settings');
    const zone = screen.getByLabelText('المنطقة الزمنية');
    expect(within(zone).getByRole('option', { name: 'الرياض (Asia/Riyadh)' })).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });
});

const HUB_SECTIONS: HubSection[] = [
  hubSection('COMPANY'),
  hubSection('ORG', { list_count: 14 }),
  hubSection('POSITIONS', { list_count: 1 }),
  hubSection('GENERAL', { changed_count: 0 }),
  hubSection('CALENDAR', {
    changed_count: 2,
    last_changed_at: '2026-12-03T07:00:00Z',
    last_changed_by: { membership_id: '11111111-1111-4111-8111-111111111111', display_name_ar: 'سارة', display_name_en: 'Sara' },
  }),
  hubSection('PAYROLL', { changed_count: 0, can_change: false }),
  hubSection('USERS'), // the users list (T-0093 part 3)
  hubSection('SECURITY', { changed_count: 1 }),
];

function hubApi(overrides: Parameters<typeof fakeApi>[0] = {}) {
  return api({
    'GET /v1/settings/hub': () => jsonResponse(200, { sections: HUB_SECTIONS }),
    'GET /v1/settings/setup': () =>
      jsonResponse(200, {
        hidden: false,
        steps: [
          { step: 'COMPANY_PROFILE', section: 'COMPANY', done: true },
          { step: 'WORK_WEEK', section: 'CALENDAR', done: true },
          { step: 'HOLIDAYS', section: 'CALENDAR', done: false },
        ],
      }),
    ...overrides,
  });
}

describe('privacy contact while self-punch is on (u648-10)', () => {
  const MISSING = /Employee self-punch is on and the privacy contact is empty/;
  const rows = (enabled: boolean, contact: string) => [
    ...allSettings(),
    setting('time.self_punch.enabled', 'ATTENDANCE', 'BOOLEAN', enabled, false),
    setting('privacy.contact', 'GENERAL', 'STRING', contact, ''),
  ];

  it('the attendance page warns and links to the privacy contact', async () => {
    const { client } = api({}, rows(true, ''));
    renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    expect(await screen.findByText(MISSING)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Enter the privacy contact' })).toHaveAttribute('href', '/admin/settings/general?focus=privacy.contact');
  });

  it('the general page warns until a contact is typed; nothing when self-punch is off', async () => {
    const { client } = api({}, rows(true, '  '));
    const { user, unmount } = renderScreen(<SettingsSectionPage def={def('general')} />, { client, locale: 'en' });
    expect(await screen.findByText(MISSING)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Enter the privacy contact' })).toBeNull();
    await user.type(screen.getByLabelText('Privacy contact'), 'privacy@example.test');
    expect(screen.queryByText(MISSING)).toBeNull();
    unmount();
    const off = api({}, rows(false, ''));
    renderScreen(<SettingsSectionPage def={def('attendance')} />, { client: off.client, locale: 'en' });
    expect(await screen.findByLabelText('Employees check in themselves')).not.toBeChecked();
    expect(screen.queryByText(MISSING)).toBeNull();
  });

  it('turning self-punch on with no contact says so in the review too', async () => {
    const { client } = api({}, rows(false, ''));
    const { user } = renderScreen(<SettingsSectionPage def={def('attendance')} />, { client, locale: 'en' });
    await user.click(await screen.findByLabelText('Employees check in themselves'));
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    const dialog = await screen.findByRole('dialog', { name: 'Review changes' });
    expect(within(dialog).getByText(MISSING)).toBeInTheDocument();
  });
});

describe('settings hub (spec 08 §1)', () => {
  it('shows only the sections the server lists, per cluster, with their status lines', async () => {
    const { client } = hubApi();
    renderScreen(<SettingsHubPage />, { client, locale: 'en', permissions: grantedPermissions([]) });
    expect(await screen.findByRole('heading', { level: 1, name: 'Settings' })).toBeInTheDocument();
    const company = await screen.findByRole('region', { name: 'Company and structure' });
    expect(within(company).getByRole('link', { name: /Org structure.*14 units/ })).toHaveAttribute('href', '/people/org');
    expect(within(company).getByRole('link', { name: /Job titles.*1 job title/ })).toBeInTheDocument();
    const time = screen.getByRole('region', { name: 'Time, attendance and leave' });
    expect(within(time).getByRole('link', { name: /General and dates.*On default settings/ })).toBeInTheDocument();
    expect(within(time).getByRole('link', { name: /Work week and calendar.*2 settings changed.*Sara/ })).toHaveAttribute(
      'href',
      '/admin/settings/calendar',
    );
    expect(screen.getByRole('link', { name: /Attendance-linked pay policies.*View only/ })).toBeInTheDocument();
    // The users list (T-0093 part 3) sits with the security sections.
    const security = screen.getByRole('region', { name: 'Security and alerts' });
    expect(within(security).getByRole('link', { name: /^Users/ })).toHaveAttribute('href', '/admin/users');
    // Not listed by the server → no card, no count.
    expect(screen.queryByRole('link', { name: /Roles and permissions/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Processes and templates' })).not.toBeInTheDocument();
  });

  it('the holder of the task rules finds their card and its search words, though the server does not list it (T-0148 W2)', async () => {
    const { client } = hubApi();
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en', permissions: grantedPermissions(['tasks.rule.manage']) });
    const processes = await screen.findByRole('region', { name: 'Processes and templates' });
    expect(within(processes).getByRole('link', { name: /Automatic tasks/ })).toHaveAttribute('href', '/tasks/rules');
    await user.type(screen.getByRole('combobox'), 'workflow');
    expect(await screen.findByRole('option', { name: /Automatic tasks/ })).toBeInTheDocument();
  });

  it('the setup bar opens the checklist; each step is ticked by the server and links to its section', async () => {
    const { client, requests } = hubApi();
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    expect(await screen.findByText('Company setup: 2 of 3 steps done')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Continue setup' }));
    const drawer = await screen.findByRole('dialog', { name: 'Company setup' });
    expect(within(drawer).getByText("This year's public holidays")).toHaveTextContent('(Not done yet)');
    expect(within(drawer).getByText('Work week and rest days')).toHaveTextContent('(Done)');
    expect(within(drawer).getByRole('link', { name: "Open: This year's public holidays" })).toHaveAttribute(
      'href',
      '/admin/settings/calendar',
    );
    await user.click(within(drawer).getByRole('button', { name: 'Hide checklist' }));
    expect(await screen.findByText(/The checklist is hidden/)).toBeInTheDocument();
    expect(requests.find((r) => r.method === 'PATCH')?.body).toEqual({
      changes: [{ key: 'setup.checklist_hidden', value: true }],
    });
    expect(screen.queryByText('Company setup: 2 of 3 steps done')).not.toBeInTheDocument();
  });

  it('a refused «hide» names the right the server asks for (u380-7)', async () => {
    const { client } = hubApi({ 'PATCH /v1/tenancy/settings': () => errorResponse(403, 'FORBIDDEN') });
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Continue setup' }));
    const drawer = await screen.findByRole('dialog', { name: 'Company setup' });
    await user.click(within(drawer).getByRole('button', { name: 'Hide checklist' }));
    expect(await within(drawer).findByRole('alert')).toHaveTextContent(
      'Hiding it needs the "Change company settings" permission.',
    );
  });

  it('no setup bar when the checklist is denied (not owner / HR admin)', async () => {
    const { client } = hubApi({ 'GET /v1/settings/setup': () => errorResponse(403, 'FORBIDDEN') });
    renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    await screen.findByRole('region', { name: 'Company and structure' });
    expect(screen.queryByRole('button', { name: 'Continue setup' })).not.toBeInTheDocument();
  });

  it('typing «الويكند» shows «أيام الراحة الأسبوعية» first; Enter opens the calendar section on that key (§9 check 1)', async () => {
    const { client } = hubApi();
    const { user } = renderScreen(<SettingsHubPage />, { client });
    const box = await screen.findByRole('combobox', { name: 'البحث في الإعدادات' });
    await screen.findByRole('region', { name: 'الشركة والهيكل' });
    await user.type(box, 'الويكند');
    const options = await screen.findAllByRole('option');
    expect(options[0]).toHaveTextContent('أيام الراحة الأسبوعية');
    expect(options[0]).toHaveTextContent('أسبوع العمل والتقويم › أيام العمل');
    expect(box).toHaveAttribute('aria-activedescendant', options[0]?.id);
    await user.keyboard('{Enter}');
    expect(`${window.location.pathname}${window.location.search}`).toBe(
      '/admin/settings/calendar?focus=work.weekend_days',
    );
  });

  it('search folds letter forms and finds English words too; arrows move; nothing found suggests sections', async () => {
    const { client } = hubApi();
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    const box = await screen.findByRole('combobox', { name: 'Search settings' });
    await screen.findByRole('region', { name: 'Company and structure' });
    await user.type(box, 'session');
    const options = await screen.findAllByRole('option');
    expect(options.map((o) => o.textContent)).toEqual(
      expect.arrayContaining([expect.stringContaining('Inactivity timeout (minutes)')]),
    );
    await user.keyboard('{ArrowDown}');
    expect(box).toHaveAttribute('aria-activedescendant', options[1]?.id);
    await user.clear(box);
    await user.type(box, 'zzzz');
    expect(await screen.findByText('Nothing found for "zzzz". Try another word.')).toBeInTheDocument();
    // The popular sections the caller may open, not the first three cards (u380-5).
    const suggest = screen.getByText('Suggestions:').parentElement as HTMLElement;
    expect(within(suggest).getAllByRole('link').map((a) => a.textContent)).toEqual([
      'Work week and calendar',
      'Attendance-linked pay policies',
      'Sign-in and security',
    ]);
    // Keys of sections the caller cannot see are not searchable.
    await user.clear(box);
    await user.type(box, 'grace');
    expect(screen.queryByText('Grace minutes per month')).not.toBeInTheDocument();
  });

  it('«/» focuses the search box, not while typing elsewhere', async () => {
    const { client } = hubApi();
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    const box = await screen.findByRole('combobox', { name: 'Search settings' });
    await screen.findByRole('region', { name: 'Company and structure' });
    await user.keyboard('/');
    expect(box).toHaveFocus();
    expect(box).toHaveValue('');
  });

  it('remembers recently opened sections (this browser only)', async () => {
    window.localStorage.setItem('datropix.settings.recent', JSON.stringify(['SECURITY', 'ROLES', 'nonsense']));
    const { client } = hubApi();
    renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    const recent = await screen.findByRole('navigation', { name: 'Recently opened:' });
    // ROLES is not visible to this caller → left out.
    expect(within(recent).getAllByRole('link').map((a) => a.textContent)).toEqual(['Sign-in and security']);
  });

  it('the insurance rates stand there by their own name, for who may read the pay components (q1036-3)', async () => {
    window.localStorage.setItem('datropix.settings.recent', JSON.stringify(['SOCIAL_INSURANCE', 'PAY_COMPONENTS']));
    const sections = [...HUB_SECTIONS.filter(({ section }) => section !== 'PAY_COMPONENTS'), hubSection('PAY_COMPONENTS')];
    const { client } = hubApi({ 'GET /v1/settings/hub': () => jsonResponse(200, { sections }) });
    renderScreen(<SettingsHubPage />, { client, locale: 'en', permissions: grantedPermissions(['payroll.run.read']) });
    const recent = within(await screen.findByRole('navigation', { name: 'Recently opened:' }));
    expect(recent.getAllByRole('link').map((a) => [a.textContent, a.getAttribute('href')])).toEqual([
      ['Social insurance', '/admin/settings/social-insurance'],
      ['Pay components', '/admin/settings/pay-components'],
    ]);
  });

  it('the pay groups and the loan policy have a card of their own, for who may open them (T-0280 S2)', async () => {
    const sections = [...HUB_SECTIONS, hubSection('LOANS', { changed_count: 0 })];
    const { client } = hubApi({ 'GET /v1/settings/hub': () => jsonResponse(200, { sections }), 'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: loanSettings() }) });
    const { user } = renderScreen(<SettingsHubPage />, { client, locale: 'en', permissions: grantedPermissions(['payroll.run.read', 'loans.loan.manage']) });
    const pay = await screen.findByRole('region', { name: 'Pay and entitlements' });
    expect(within(pay).getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual(['/payroll/pay-groups', '/admin/settings/pay-components?tab=loans', '/admin/settings/payroll']);
    // One rule of the policy opens on its tab, with the focus on it.
    await user.type(screen.getByRole('combobox'), 'probation');
    expect(await screen.findByRole('option', { name: /No loan during probation/ })).toHaveTextContent('Loan policy › Loans');
    await user.keyboard('{Enter}');
    expect(window.location.pathname + window.location.search).toBe('/admin/settings/pay-components?tab=loans&focus=loans.block_on_probation');
  });

  it('the loan policy is there for a reader of the settings too, and not without the server saying so (q985-2)', async () => {
    const loans = () => screen.queryByRole('link', { name: /Loan policy/ });
    const reader = grantedPermissions(['platform.settings.read']);
    const with_ = hubApi({ 'GET /v1/settings/hub': () => jsonResponse(200, { sections: [hubSection('GENERAL'), hubSection('LOANS', { can_change: false })] }) });
    const first = renderScreen(<SettingsHubPage />, { client: with_.client, locale: 'en', permissions: reader });
    await screen.findByRole('link', { name: /General and dates/ });
    expect(loans()).toHaveTextContent('View only');
    first.unmount();
    const without = hubApi({ 'GET /v1/settings/hub': () => jsonResponse(200, { sections: [hubSection('GENERAL')] }) });
    renderScreen(<SettingsHubPage />, { client: without.client, locale: 'en', permissions: reader });
    await screen.findByRole('link', { name: /General and dates/ });
    expect(loans()).toBeNull();
  });

  it('denied when the caller may open no section', async () => {
    const { client } = hubApi({ 'GET /v1/settings/hub': () => errorResponse(403, 'FORBIDDEN') });
    renderScreen(<SettingsHubPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
  });
});

describe('addresses (spec 08 §4)', () => {
  it('a section that lives elsewhere redirects; an unknown slug goes back to the hub', async () => {
    const { client } = api();
    window.history.replaceState(null, '', '/admin/settings/roles');
    const first = renderScreen(<SettingsRoutePage />, { client, locale: 'en' });
    await waitFor(() => expect(window.location.pathname).toBe('/admin/roles'));
    first.unmount();
    window.history.replaceState(null, '', '/admin/settings/nope');
    renderScreen(<SettingsRoutePage />, { client, locale: 'en' });
    await waitFor(() => expect(window.location.pathname).toBe('/admin/settings'));
  });

  it('opens a key section by its slug', async () => {
    const { client } = api();
    window.history.replaceState(null, '', '/admin/settings/discipline');
    renderScreen(<SettingsRoutePage />, { client, locale: 'en' });
    expect(await screen.findByLabelText("Days for the employee's statement")).toHaveValue('5');
    expect(screen.getByRole('link', { name: 'Violations table' })).toHaveAttribute('href', '/discipline/table');
  });
});

describe('rules views', () => {
  it('GOSI rates: one card per regime version, shares in percent, the "check" badge', async () => {
    const { client } = api({
      'GET /v1/payroll/gosi-rates': () =>
        jsonResponse(200, {
          items: [
            {
              id: 'g1',
              regime: 'SAUDI_NEW',
              effective_from: '2024-07-03',
              employee_rate_bp: 975,
              employer_rate_bp: 1175,
              min_wage: 150000,
              max_wage: 4500000,
              needs_verification: true,
              note: null,
              created_at: '2026-01-01T00:00:00Z',
            },
          ],
        }),
    });
    await act(async () => {
      renderScreen(<GosiRatesPage def={def('pay-components')} />, { client, locale: 'en' });
    });
    expect(await screen.findByText('Saudi (new system)')).toBeInTheDocument();
    expect(screen.getByText('9.75 %')).toBeInTheDocument();
    expect(screen.getByText('11.75 %')).toBeInTheDocument();
    expect(screen.getByText('Check with GOSI')).toBeInTheDocument();
  });

  it('EOS rules: newest version first, the one in force marked', async () => {
    const rules = {
      days_per_year: 365,
      first_years: 5,
      first_rate_bp: 5000,
      after_rate_bp: 10000,
      wage_components: ['BASIC', 'HOUSING'],
      leave_wage_components: ['BASIC'],
      leave_days_per_month: 30,
      resignation_tiers: [
        { min_years: 2, numerator: 1, denominator: 3 },
        { min_years: 5, numerator: 2, denominator: 3, exceeding: true },
      ],
      awards: { RESIGNATION: 'RESIGNATION_TIERS', ART_80_DISMISSAL: 'NONE' },
    };
    const { client } = api({
      'GET /v1/eos/rules': () =>
        jsonResponse(200, {
          items: [
            { id: 'v1', effective_from: '2020-01-01', rules, needs_verification: true, created_at: '2026-01-01T00:00:00Z' },
            { id: 'v2', effective_from: '2099-01-01', rules, needs_verification: false, created_at: '2026-01-01T00:00:00Z' },
          ],
        }),
    });
    renderScreen(<EosRulesPage def={def('eos')} />, { client, locale: 'en' });
    const versions = await screen.findAllByRole('heading', { level: 3 });
    expect(versions[0]).toHaveTextContent('2099');
    expect(screen.getAllByText('In force')).toHaveLength(1);
    expect(screen.getAllByText('More than 5 years: 2/3 of the award')).toHaveLength(2);
    expect(screen.getAllByText('By resignation tiers')).toHaveLength(2);
    // For the award and for the leave, in both versions (q1006-1).
    expect(screen.getAllByText(/, and every monthly allowance of the employee; an amount with a formula counts its full-month result\.$/)).toHaveLength(4);
  });
});

describe('search index and catalog', () => {
  it('normalises Arabic letter forms, tashkeel and tatweel (spec 08 §6.2)', () => {
    expect(normalize('الإجـازة السَّنويّة')).toBe('الاجازه السنويه');
    expect(normalize('مُستوى')).toBe('مستوي');
    expect(normalize('Session')).toBe('session');
  });

  it('ranks a label match before a synonym match', () => {
    const index = buildIndex([
      { id: 'a', kind: 'setting', label: 'Other', breadcrumb: '', href: '/a', words: 'weekend' },
      { id: 'b', kind: 'setting', label: 'Weekend days', breadcrumb: '', href: '/b', words: '' },
    ]);
    expect(search(index, 'weekend').map((e) => e.id)).toEqual(['b', 'a']);
    expect(search(index, '  ')).toEqual([]);
  });

  it('every key the server returns has an Arabic and English label, description and search words (§9 check 7)', () => {
    for (const { key, group } of allSettings()) {
      if (group === 'SETUP') continue; // changed from the checklist drawer, not a section page
      const known = i18nKeyOf(key);
      for (const locale of ['ar', 'en'] as const) {
        const strings = adminResources[locale] as unknown as {
          settings: { key: Record<string, { label?: string; desc?: string }> };
          hub: { key_syn: Record<string, string> };
        };
        expect(strings.settings.key[known]?.label, `${locale} ${key} label`).toBeTruthy();
        expect(strings.settings.key[known]?.desc, `${locale} ${key} desc`).toBeTruthy();
        expect(strings.hub.key_syn[known], `${locale} ${key} search`).toBeTruthy();
      }
      expect(sectionOfGroup(group), `${key} has a section`).toBeDefined();
    }
  });

  it('every section has copy in both languages, and the menu entry needs exactly the sections\' read codes', () => {
    for (const { section } of SECTIONS) {
      for (const locale of ['ar', 'en'] as const) {
        const hub = (adminResources[locale] as unknown as { hub: Record<string, Record<string, string>> }).hub;
        expect(hub.section?.[section], `${locale} ${section}`).toBeTruthy();
        expect(hub.desc?.[section], `${locale} ${section} desc`).toBeTruthy();
      }
    }
    expect([...(ROUTE_PERMISSIONS['/admin/settings'] ?? [])].sort()).toEqual([...HUB_MENU_CODES].sort());
    // Who manages loans and nothing else has the way to the loan policy (q985-1).
    expect(mayListRoute('/admin/settings', (code) => code === 'loans.loan.manage')).toBe(true);
  });

  it('history rows keep only the given keys', () => {
    const rows = historyRows(
      [auditEvent({ id: 'x', before: fields({ a: 1, b: 2 }), after: fields({ a: 3, b: 4 }) })],
      new Set(['a']),
    );
    expect(rows.map((r) => [r.key, r.before, r.after])).toEqual([['a', 1, 3]]);
  });

  it('percentOf shows basis points as a percentage', () => {
    expect(percentOf(975)).toBe('9.75 %');
    expect(percentOf(1000)).toBe('10 %');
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

  it('Ramadan rows: same hints as the server (missing, order, > 40 days, overlap)', () => {
    const rows = ramadanRows(['2026-02-18/2026-03-19', '2027-02-08/', '2028-03-01/2028-01-01', '2029-01-01/2029-03-01', '2026-03-10/2026-03-30']);
    expect(ramadanProblems(rows)).toEqual(['OVERLAP', 'MISSING', 'ORDER', 'TOO_LONG', 'OVERLAP']);
    expect(ramadanValue(rows.slice(0, 1))).toEqual(['2026-02-18/2026-03-19']);
    expect(ramadanProblems(ramadanRows(['2026-02-18/2026-03-29']))).toEqual([null]); // exactly 40 days
    expect(ramadanRows('nonsense')).toEqual([]);
  });

  it('orders weekdays from the week start', () => {
    expect(weekdaysFrom(1)).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(weekdaysFrom(6)).toEqual([6, 7, 1, 2, 3, 4, 5]);
    expect(weekdaysFrom(99)[0]).toBe(7);
  });
});

it('a list inside a section is offered only to whoever may open it', () => {
  const { client } = api();
  const link = () => screen.queryByRole('link', { name: 'Addition and deduction names' });
  const without = renderScreen(<SectionLinks def={def('payroll')} />, { client, locale: 'en', permissions: grantedPermissions(['payroll.component.manage']) });
  expect(screen.getAllByRole('link').length).toBeGreaterThan(0);
  expect(link()).toBeNull();
  without.unmount();
  renderScreen(<SectionLinks def={def('payroll')} />, { client, locale: 'en', permissions: grantedPermissions(['payroll.run.manage']) });
  expect(link()).toHaveAttribute('href', '/payroll/names');
});
