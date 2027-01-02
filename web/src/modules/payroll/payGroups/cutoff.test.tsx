import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { groupSettingsOf } from '@/mocks/payGroupPageMock';
import { addPayGroup, payGroupsOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { until } from '@/test/until';
import { PAYROLL_PATHS } from '../paths';
import { cutoffReleased, cutoffShown, oddLength, payDaysAfter } from './cutoffModel';
import type { GroupSettings } from './groupSettingsModel';
import { MoveCutoffs } from './MoveCutoffs';
import { GroupSettingsPage } from './GroupSettingsPage';

// The cut-off day of a pay group and the last day of one month (T-0288).
vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const failed = (field: string, code: string) => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field, code }] } }, { status: 409 });
const SETTINGS = '*/v1/payroll/pay-groups/:id/settings';
const WINDOW = '*/v1/payroll/pay-groups/:id/windows/:month';

function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 3 });
  const payroll = createPayrollDb({ people, today: '2026-12-18' });
  const group = addPayGroup(payroll, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'عمال المصنع' });
  const puts: Array<{ url: string; body: unknown }> = [];
  const record = async ({ request }: { request: Request }) => {
    puts.push({ url: new URL(request.url).pathname.replace(/.*pay-groups\/[^/]+/, ''), body: await request.clone().json() });
    return undefined;
  };
  const client = createMockApiClient([http.put(SETTINGS, record), http.put(WINDOW, record), ...first, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, group, puts, store: payGroupsOf(payroll), now: groupSettingsOf(payroll, group.id) };
}

async function open(api: ReturnType<typeof setup>) {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id));
  const view = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: HR });
  await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' });
  return view;
}
const cutoff = () => screen.getByRole('combobox', { name: 'تاريخ الاستقطاع' });
const save = () => screen.getByRole('button', { name: 'حفظ التغييرات' });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the cut-off day', () => {
  it('shows the days of the next months before it is saved, and the length of the first', async () => {
    const api = setup();
    const { user } = await open(api);
    expect(cutoff()).toHaveDisplayValue('الشهر الميلادي كاملًا');
    await user.selectOptions(cutoff(), '25');
    const preview = (await screen.findByText('أيام الحضور في المسيرات القادمة')).parentElement!;
    expect(within(preview).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      expect.stringMatching(/ديسمبر 2026.*01 ديسمبر.*25 ديسمبر 2026 \(25 يومًا\)/),
      expect.stringMatching(/يناير 2027.*26 ديسمبر.*25 يناير 2027 \(31 يومًا\)/),
      expect.stringMatching(/فبراير 2027.*26 يناير.*25 فبراير 2027 \(31 يومًا\)/),
    ]);
    expect(preview).toHaveTextContent('الفترة الأولى 25 يومًا فقط');
    expect(preview).toHaveTextContent('راتب الشهر لا يتغيّر');
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.puts).toEqual([{ url: '/settings', body: expect.objectContaining({ cutoff_day: 25, expected_version: 1 }) }]);
    expect(api.now.cutoff_day).toBe(25);
  });

  it('is left out of the save of another setting, which a server of the release before would refuse', async () => {
    const api = setup();
    api.now.cutoff_day = 25;
    const { user } = await open(api);
    const payDay = screen.getByRole('combobox', { name: 'تاريخ صرف الحوالة' });
    // The pay days begin after the cut-off day, and it is not one of them.
    expect(within(payDay).getAllByRole('option').map((one) => (one as HTMLOptionElement).value).slice(0, 3)).toEqual(['', '26', '27']);
    await user.selectOptions(payDay, '28');
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
    expect(api.puts[0]!.body).not.toHaveProperty('cutoff_day');
    expect(api.now).toMatchObject({ cutoff_day: 25, pay_day: 28 });
  });

  it.each([
    ['GROUP_RUN_OPEN', /للمجموعة مسير لم يُقفل بعد/],
    ['SHEET_CONFIRMED', /أعد فتح الكشف/],
  ])('a refusal says what to do first: %s', async (code, words) => {
    const api = setup([http.put(SETTINGS, () => failed('cutoff_day', code))]);
    const { user } = await open(api);
    await user.selectOptions(cutoff(), '25');
    await screen.findByText('أيام الحضور في المسيرات القادمة');
    await user.click(save());
    expect(await screen.findByRole('alert')).toHaveTextContent(words);
    expect(cutoff()).toHaveValue('25');
    expect(api.now.cutoff_day).toBeNull();
  });

  it('is not saved while its days are not known: the reader sees them first', async () => {
    const down = { on: true };
    const api = setup([http.get(`${SETTINGS}/cutoff-preview`, () => (down.on ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const { user } = await open(api);
    await user.selectOptions(cutoff(), '25');
    const again = await screen.findByRole('button', { name: /حاول|إعادة/ });
    await user.click(save());
    expect(api.puts).toEqual([]);
    down.on = false;
    await user.click(again);
    await screen.findByText('أيام الحضور في المسيرات القادمة');
    await user.click(save());
    expect(await screen.findByText('حُفظت التغييرات.')).toBeInTheDocument();
  });
});

describe('the last day of one month', () => {
  const change = () => screen.getByRole('button', { name: 'تغيير لهذا الشهر' });
  async function dialog(user: Awaited<ReturnType<typeof open>>['user']) {
    await user.click(change());
    return within(await screen.findByRole('dialog'));
  }
  const pick = async (user: Awaited<ReturnType<typeof open>>['user'], field: HTMLElement, date: string) => {
    await user.clear(field);
    await user.type(field, date);
  };

  it('is changed for that month alone, and taken back to the cut-off day', async () => {
    const api = setup();
    api.now.cutoff_day = 25;
    const { user } = await open(api);
    const box = await dialog(user);
    expect(box.getByText('بداية الفترة').nextSibling).toHaveTextContent('1 ديسمبر 2026');
    const to = box.getByLabelText(/نهاية الفترة/);
    expect(to).toHaveValue('2026-12-25');
    await pick(user, to, '2026-12-20');
    expect(to).toHaveAccessibleDescription(/20 يومًا من 1 ديسمبر 2026/);
    await user.click(box.getByRole('button', { name: 'تأكيد' }));
    expect(await screen.findByText('حُدّد آخر يوم لهذا الشهر يدويًا.')).toBeInTheDocument();
    expect(api.puts).toEqual([{ url: '/windows/2026-12', body: { to: '2026-12-20', expected_version: 1 } }]);
    expect(api.now).toMatchObject({ cutoff_day: 25, windows: { '2026-12': '2026-12-20' } });
    const again = await dialog(user);
    await user.click(again.getByRole('button', { name: 'إعادته إلى تاريخ الاستقطاع (25 من كل شهر)' }));
    await until(() => expect(api.now.windows).toEqual({}));
    expect(api.puts[1]!.body).toEqual({ to: null, expected_version: 2 });
  });

  it('a day of another month is refused at the field, before the server is asked', async () => {
    const api = setup();
    const { user } = await open(api);
    const box = await dialog(user);
    await pick(user, box.getByLabelText(/نهاية الفترة/), '2027-01-05');
    await user.click(box.getByRole('button', { name: 'تأكيد' }));
    expect(box.getByLabelText(/نهاية الفترة/)).toBeInvalid();
    expect(api.puts).toEqual([]);
  });

  it('changed meanwhile: nothing is written over it, the days of now stand in the dialog', async () => {
    const api = setup();
    const { user } = await open(api);
    const box = await dialog(user);
    await pick(user, box.getByLabelText(/نهاية الفترة/), '2026-12-20');
    Object.assign(api.now, { version: 2, windows: { '2026-12': '2026-12-28' } });
    await user.click(box.getByRole('button', { name: 'تأكيد' }));
    expect(await box.findByRole('alert')).toHaveTextContent('راجع الأيام ثم أكّد مرة أخرى');
    expect(api.now.windows['2026-12']).toBe('2026-12-28');
    await user.click(box.getByRole('button', { name: 'تأكيد' }));
    await until(() => expect(api.now.windows['2026-12']).toBe('2026-12-20'));
  });

  it.each([
    ['month', 'GROUP_RUN_SENT', /أُرسل مسير هذا الشهر/],
    ['month', 'NEXT_MONTH_COUNTED', /مسير مجموعة أخرى/],
    ['to', 'SHEET_CONFIRMED', /كشف الحضور مؤكد/],
  ])('a refusal is said in its own words: %s %s', async (field, code, words) => {
    const api = setup([http.put(WINDOW, () => failed(field, code))]);
    const { user } = await open(api);
    const box = await dialog(user);
    await pick(user, box.getByLabelText(/نهاية الفترة/), '2026-12-20');
    await user.click(box.getByRole('button', { name: 'تأكيد' }));
    expect(await box.findByRole('alert')).toHaveTextContent(words);
  });
});

it('who may not change them reads the day and its days', async () => {
  const api = setup();
  api.store.settingsAllowed = false;
  api.now.cutoff_day = 25;
  await open(api);
  expect(screen.getByText('25 من كل شهر')).toBeInTheDocument();
  expect(screen.getByText(/25 ديسمبر 2026/)).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'تغيير لهذا الشهر' })).toBeNull();
});

describe('the release', () => {
  const settings = (over: Partial<GroupSettings>) => ({ cutoff_day: null, next_window: { month: '2026-12', from: '2026-12-01', to: '2026-12-31', days: 31, set_by_hand: false }, ...over }) as GroupSettings;
  it('a production build offers it only when it is turned on for that build', () => {
    expect(cutoffReleased('production', undefined)).toBe(false);
    expect(cutoffReleased('production', 'on')).toBe(true);
    expect(cutoffReleased('mock', undefined)).toBe(true);
  });
  it('what a group has already is shown all the same; a server that does not know it shows nothing', () => {
    expect(cutoffShown(settings({}), false)).toBe(false);
    expect(cutoffShown(settings({ cutoff_day: 25 }), false)).toBe(true);
    expect(cutoffShown(settings({ cutoff_day: undefined, next_window: undefined }), true)).toBe(false);
  });
});

it('the pay days start after the cut-off day; a length no month has is named', () => {
  expect(payDaysAfter(null, null)).toHaveLength(31);
  expect(payDaysAfter(30, null).slice(0, 2)).toEqual([31, 1]);
  expect(payDaysAfter(30, 30)).toContain(30);
  expect([27, 28, 31, 32].map((days) => oddLength({ days }))).toEqual(['short', null, null, 'long']);
});

describe('before somebody moves between two groups', () => {
  it('names the cut-off day of each when they differ', async () => {
    const api = setup();
    api.now.cutoff_day = 25;
    const other = { ...api.group, id: api.store.groups.find((group) => group.is_default)!.id, name_ar: 'الأساسية' };
    renderScreen(<MoveCutoffs groups={[api.group, other]} />, { client: api.client, permissions: HR });
    expect(await screen.findByText('تاريخ الاستقطاع مختلف بين المجموعتين')).toBeInTheDocument();
    expect(screen.getAllByRole('listitem').map((item) => item.textContent)).toEqual(['عمال المصنع: 25 من كل شهر', 'الأساسية: الشهر الميلادي كاملًا']);
  });
});
