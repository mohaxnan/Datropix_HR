import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { navigate } from '@/app/router';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from '../../payrollApi';

// The switch of an addition or a deduction somebody enters, for one pay group (T-0280 S3k, server `payroll::item_settings`).
vi.setConfig({ testTimeout: 30_000 });

const SETTING = '*/v1/payroll/pay-items/:kind/:code/setting';
const FOLLOW = 'اتباع الشركة';
const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details } }, { status });

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const shops = addPayGroup(db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'الفروع', name_en: 'Shops' });
  const puts: Array<{ code: string; group: string | null; body: Record<string, unknown> }> = [];
  const spy = http.put(SETTING, async ({ request, params }) => {
    puts.push({ code: String(params.code), group: new URL(request.url).searchParams.get('pay_group_id'), body: (await request.clone().json()) as Record<string, unknown> });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]);
  const state = async (kind: 'ADDITION' | 'DEDUCTION', code: string) => (await payrollApi.payItemSetting(client, kind, code, shops.id)).data!;
  return { db, shops, puts, client, state };
}
type Api = ReturnType<typeof setup>;

function open(api: Api, tab: 'additions' | 'deductions' = 'additions', { change = true, group = true, locale }: { change?: boolean; group?: boolean; locale?: 'en' } = {}) {
  window.history.replaceState(null, '', `/admin/settings/pay-components?tab=${tab}${group ? `&group=${api.shops.id}` : ''}`);
  return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.run.manage', ...(change ? ['payroll.component.manage'] : [])]), ...(locale ? { locale } : {}) });
}
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-item="${code}"]`)!);
const shown = (code: string) => waitFor(() => expect(row(code).getByText(/^(نشطة|غير نشط)$/)).toBeInTheDocument());
const dialog = async () => within(await screen.findByRole('dialog'));

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the switch of an entered item for a pay group', () => {
  it('follows the company until it is switched, and can follow it again; the other things the group states stay', async () => {
    const api = setup();
    await payrollApi.setPayItemSetting(api.client, 'ADDITION', 'BONUS', api.shops.id, { expected_version: 0, enabled: null, payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN' });
    api.puts.length = 0;
    const { user } = open(api);
    await shown('BONUS');
    await user.click(screen.getByRole('button', { name: 'معلومات عن «إضافات متغيرة»' }));
    expect(await screen.findByText('القائمة واحدة لكل مجموعات الرواتب. التفعيل والإيقاف هنا لهذه المجموعة وحدها.')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(row('BONUS').getByText('نشطة')).toBeInTheDocument();
    expect(row('BONUS').queryByRole('button', { name: new RegExp(FOLLOW) })).toBeNull();
    await user.click(row('BONUS').getByRole('switch'));
    expect(await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».')).toBeInTheDocument();
    await waitFor(() => expect(row('BONUS').getByText('غير نشط')).toBeInTheDocument());
    // Nobody has it: it is saved without a question, and the focus stays where it was.
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(row('BONUS').getByRole('switch')).toHaveFocus();
    await user.click(row('BONUS').getByRole('button', { name: 'معلومات عن «مكافأة»' }));
    expect(await screen.findByText('التفعيل خاص بهذه المجموعة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(row('COMMISSION').getByText('نشطة')).toBeInTheDocument();
    expect(api.puts).toEqual([{ code: 'BONUS', group: api.shops.id, body: expect.objectContaining({ expected_version: 1, enabled: false, payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN' }) }]);

    await user.click(row('BONUS').getByRole('button', { name: new RegExp(FOLLOW) }));
    expect(await screen.findByText('«مكافأة» يتبع الآن إعداد الشركة في مجموعة الرواتب «الفروع»، وهو مفعّل.')).toBeInTheDocument();
    expect(api.puts[1]!.body).toHaveProperty('enabled', null);
    expect(await api.state('ADDITION', 'BONUS')).toMatchObject({ enabled: true, enabled_inherited: true, payment_way: 'OUTSIDE_RUN' });
  });

  it('a deduction that is off for the company can be on for the group alone', async () => {
    const api = setup();
    await payrollApi.updatePayItem(api.client, 'DEDUCTION', 'TRAFFIC_FINE', { expected_version: 0, stopped: true });
    const { user } = open(api, 'deductions');
    await shown('TRAFFIC_FINE');
    expect(row('TRAFFIC_FINE').getByText('غير نشط')).toBeInTheDocument();
    await user.click(row('TRAFFIC_FINE').getByRole('switch'));
    await waitFor(() => expect(row('TRAFFIC_FINE').getByText('نشطة')).toBeInTheDocument());
    expect(await api.state('DEDUCTION', 'TRAFFIC_FINE')).toMatchObject({ enabled: true, enabled_inherited: false });
  });

  it('an addition no page fills yet is locked by how it stands in the group, not in the company (q1102-2)', async () => {
    const api = setup();
    const on = 'ADD_READY_EXPENSE_CLAIM';
    // Off for the company and on for the group alone.
    api.db.payItems.ready.set(on, { description: null, stopped_at: '2026-12-01T00:00:00Z', version: 1 });
    await payrollApi.setPayItemSetting(api.client, 'ADDITION', on, api.shops.id, { expected_version: 0, enabled: true });
    api.puts.length = 0;
    open(api);
    await shown(on);
    expect(row(on).getByRole('switch')).toBeChecked();
    expect(row(on).getByRole('switch')).toBeDisabled();
    // Following the company would turn it off.
    expect(row(on).queryByRole('button', { name: new RegExp(FOLLOW) })).toBeNull();
    expect(row('ADD_READY_BUSINESS_TRIP').getByRole('switch')).toBeEnabled();
  });

  it('business trips of the group are open: it says how many, and is off when there are none', async () => {
    let held = true;
    const api = setup([http.put(SETTING, () => (held ? refusal(409, 'CONFLICT', [{ field: 'stopped', code: 'IN_OPEN_TRIPS' }, { field: 'trip_count', code: '2' }]) : undefined))]);
    const { user } = open(api);
    await shown('ADD_READY_BUSINESS_TRIP');
    await user.click(row('ADD_READY_BUSINESS_TRIP').getByRole('switch'));
    const form = await dialog();
    expect(await form.findByText(/لأن رحلات عمل تنتظر القرار، أو اعتُمدت بمبلغ لم يدخل مسيرًا بعد\. عددها: 2\./)).toBeInTheDocument();
    held = false;
    await user.click(form.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «رحلة عمل» لمجموعة الرواتب «الفروع».')).toBeInTheDocument();
  });

  it('names the runs that stand in the way, and tries again when asked', async () => {
    let held = true;
    const api = setup([http.put(SETTING, () => (held ? refusal(409, 'CONFLICT', [{ field: 'stopped', code: 'IN_OPEN_RUN' }, { field: 'open_run:run-1', code: '2026-12' }]) : undefined))]);
    const { user } = open(api);
    await shown('BONUS');
    await user.click(row('BONUS').getByRole('switch'));
    // A change that did not end well shows its question.
    const form = await dialog();
    expect(await form.findByText('لا يمكن إيقافه الآن، لأن له مبالغ في مسيرات لم تُرسل بعد:')).toBeInTheDocument();
    expect(form.getByRole('link')).toHaveAttribute('href', '/payroll/runs/run-1');
    held = false;
    await user.click(form.getByRole('button', { name: 'تحقق مرة أخرى' }));
    expect(await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».')).toBeInTheDocument();
  });

  it('somebody else was faster: nothing is saved over it until it is asked again', async () => {
    const api = setup();
    const { user } = open(api);
    await shown('BONUS');
    await payrollApi.setPayItemSetting(api.client, 'ADDITION', 'BONUS', api.shops.id, { expected_version: 0, enabled: null, payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN' });
    await user.click(row('BONUS').getByRole('switch'));
    // A change that did not end well shows its question.
    const form = await dialog();
    expect(await form.findByText(/^لم يُحفظ شيء، لأن شخصًا آخر غيّر هذا البند قبلك/)).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: 'إيقاف' }));
    await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».');
    expect(await api.state('ADDITION', 'BONUS')).toMatchObject({ enabled: false, payment_way: 'OUTSIDE_RUN' });
  });

  it('the company was switched meanwhile: the question and the answer say what following it means now', async () => {
    let raced = false;
    const api: Api = setup([
      http.put(SETTING, async () => {
        if (raced) return undefined;
        raced = true;
        await payrollApi.updatePayItem(api.client, 'ADDITION', 'BONUS', { expected_version: 0, stopped: true });
        const now = await api.state('ADDITION', 'BONUS');
        await payrollApi.setPayItemSetting(api.client, 'ADDITION', 'BONUS', api.shops.id, { expected_version: now.version, enabled: true, payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN' });
        return refusal(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      }),
    ]);
    await payrollApi.setPayItemSetting(createMockApiClient(createPayrollHandlers(api.db)), 'ADDITION', 'BONUS', api.shops.id, { expected_version: 0, enabled: true });
    const { user } = open(api);
    await shown('BONUS');
    await user.click(row('BONUS').getByRole('button', { name: new RegExp(FOLLOW) }));
    const form = await dialog();
    expect(await form.findByText(/وهو الآن موقوف/)).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: FOLLOW }));
    expect(await screen.findByText('«مكافأة» يتبع الآن إعداد الشركة في مجموعة الرواتب «الفروع»، وهو موقوف.')).toBeInTheDocument();
  });

  it('the states come with the list, in one question; when it fails nothing is guessed', async () => {
    let down = true;
    const lists: Array<string | null> = [];
    const settings: string[] = [];
    const api = setup([
      http.get('*/v1/payroll/pay-items', ({ request }) => {
        lists.push(new URL(request.url).searchParams.get('pay_group_id'));
        return down ? refusal(503, 'SERVICE_UNAVAILABLE') : undefined;
      }),
      http.get(SETTING, ({ request }) => {
        settings.push(request.url);
        return undefined;
      }),
    ]);
    const { user } = open(api);
    const again = await screen.findByRole('button', { name: /مرة أخرى|إعادة المحاولة/ });
    expect(document.querySelector('[data-item="BONUS"]')).toBeNull();
    down = false;
    await user.click(again);
    await shown('BONUS');
    expect(row('BONUS').getByRole('switch')).toBeChecked();
    expect(new Set(lists)).toEqual(new Set([api.shops.id]));
    expect(settings).toEqual([]);
  });

  it('the rest of what the group states cannot be read: nothing is sent, and it is said', async () => {
    let down = true;
    const api = setup([http.get(SETTING, () => (down ? refusal(503, 'SERVICE_UNAVAILABLE') : undefined))]);
    const { user } = open(api);
    await shown('BONUS');
    await user.click(row('BONUS').getByRole('switch'));
    // A change that did not end well shows its question.
    const form = await dialog();
    expect(await form.findByText(/لم يُحفظ/)).toBeInTheDocument();
    expect(api.puts).toEqual([]);
    down = false;
    await user.click(form.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».')).toBeInTheDocument();
  });

  it('who may only read sees the states and no switch; the company alone asks for no group', async () => {
    const asked: string[] = [];
    const api = setup([
      http.get('*/v1/payroll/pay-items', async ({ request }) => {
        const kind = new URL(request.url).searchParams.get('kind') as 'ADDITION' | 'DEDUCTION';
        const inner = createMockApiClient(createPayrollHandlers(api.db));
        return HttpResponse.json({ ...(await payrollApi.payItems(inner, kind, new URL(request.url).searchParams.get('pay_group_id') ?? undefined)).data!, may_change: false });
      }),
      http.get(SETTING, ({ request }) => {
        asked.push(request.url);
        return undefined;
      }),
    ]);
    const view = open(api, 'additions', { change: false });
    await shown('BONUS');
    expect(row('BONUS').queryByRole('switch')).toBeNull();
    view.unmount();
    asked.length = 0;
    open(api, 'additions', { group: false });
    await waitFor(() => expect(row('BONUS').getByText('نشطة')).toBeInTheDocument());
    expect(asked).toEqual([]);
  });

  it.each(['saved', 'read again'] as const)('another group is chosen before the answer comes (%s): what stands there is its own', async (late) => {
    let go = () => {};
    let hold = false;
    const wait = () => new Promise<void>((done) => (go = done));
    const api = setup([
      http.get('*/v1/payroll/pay-items', async ({ request }) => {
        if (late === 'read again' && hold && new URL(request.url).searchParams.get('pay_group_id') === api.shops.id) await wait();
        return undefined;
      }),
      http.put(SETTING, async () => {
        if (late === 'saved' && hold) await wait();
        return undefined;
      }),
    ]);
    const plant = addPayGroup(api.db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'المصنع', name_en: 'Plant' });
    await payrollApi.setPayItemSetting(api.client, 'ADDITION', 'COMMISSION', plant.id, { expected_version: 0, enabled: false });
    const { user } = open(api);
    await shown('BONUS');
    hold = true;
    await user.click(row('BONUS').getByRole('switch'));
    if (late === 'read again') await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».');
    const url = `/admin/settings/pay-components?tab=additions&group=${plant.id}`;
    act(() => {
      window.history.pushState(null, '', url);
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    const own = async () => {
      await waitFor(() => expect(row('COMMISSION').getByText('غير نشط')).toBeInTheDocument());
      expect(row('BONUS').getByText('نشطة')).toBeInTheDocument();
    };
    await own();
    expect(screen.queryByRole('dialog')).toBeNull();
    await act(async () => {
      go();
      await new Promise((done) => setTimeout(done, 80));
    });
    await own();
    expect(await api.state('ADDITION', 'BONUS')).toMatchObject({ enabled: false });
  });

  it('who has the item is asked about before it goes off', async () => {
    const api = setup([
      http.get('*/v1/payroll/pay-items', async ({ request }) => {
        const inner = createMockApiClient(createPayrollHandlers(api.db));
        const list = (await payrollApi.payItems(inner, 'ADDITION', new URL(request.url).searchParams.get('pay_group_id') ?? undefined)).data!;
        return HttpResponse.json({ ...list, items: list.items.map((item) => (item.code === 'BONUS' ? { ...item, use_count: 2 } : item)) });
      }),
    ]);
    const { user } = open(api);
    await shown('BONUS');
    await user.click(row('BONUS').getByRole('switch'));
    const form = await dialog();
    expect(form.getByText(/يسري على مجموعة الرواتب «الفروع» وحدها/)).toBeInTheDocument();
    expect(api.puts).toEqual([]);
    await user.click(form.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «مكافأة» لمجموعة الرواتب «الفروع».')).toBeInTheDocument();
  });

  it('reads in English', async () => {
    const api = setup();
    const { user } = open(api, 'additions', { locale: 'en' });
    await waitFor(() => expect(row('BONUS').getByText('Active')).toBeInTheDocument());
    await user.click(row('BONUS').getByRole('switch'));
    expect(await screen.findByText('“Bonus” is off for the pay group “Shops”.')).toBeInTheDocument();
    await user.click(row('BONUS').getByRole('button', { name: 'About “Bonus”' }));
    expect(await screen.findByText('Turned on or off for this group')).toBeInTheDocument();
  });
});

describe('the group of the address (q1152-6)', () => {
  const select = () => screen.findByRole<HTMLSelectElement>('combobox', { name: 'مجموعة الرواتب' });
  const inAddress = () => new URLSearchParams(window.location.search).get('group');

  it.each(['the form of an item', 'a new item'])('stays through %s, the way back and the other tabs', async (way) => {
    const api = setup();
    const { user } = open(api, 'deductions');
    await shown('TRAFFIC_FINE');
    await user.click(way === 'a new item' ? document.querySelector<HTMLElement>('[data-form-of="new"]')! : document.querySelector<HTMLElement>('[data-form-of="TRAFFIC_FINE"]')!);
    await screen.findByRole('form');
    expect(inAddress()).toBe(api.shops.id);
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    await shown('TRAFFIC_FINE');
    expect((await select()).value).toBe(api.shops.id);
    expect(inAddress()).toBe(api.shops.id);
    await user.click(screen.getByRole('link', { name: 'الأجور المتغيرة' }));
    await shown('BONUS');
    expect(inAddress()).toBe(api.shops.id);
    await waitFor(async () => expect((await select()).value).toBe(api.shops.id));
  });

  it('an address without a group shows the company, also after one was chosen', async () => {
    const api = setup();
    open(api, 'deductions');
    await shown('TRAFFIC_FINE');
    expect((await select()).value).toBe(api.shops.id);
    act(() => navigate('/admin/settings/pay-components?tab=deductions'));
    await waitFor(async () => expect((await select()).value).toBe(''));
  });

  it('the policies of the expenses keep it too', async () => {
    const api = setup();
    window.history.replaceState(null, '', `/admin/settings/pay-components?tab=expenses&group=${api.shops.id}`);
    const { user } = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.component.manage']) });
    await user.click((await screen.findAllByRole('link', { name: /^عرض/ }))[0]!);
    expect(new URLSearchParams(window.location.search).get('policy')).not.toBeNull();
    expect(inAddress()).toBe(api.shops.id);
  });
});
