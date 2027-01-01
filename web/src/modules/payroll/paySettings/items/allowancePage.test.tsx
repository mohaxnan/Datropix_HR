import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The form of an allowance as a page of its own (T-0280 S3). What it checks and saves of a formula: `formulaEditor.test.tsx`.

vi.setConfig({ testTimeout: 30_000 });

const ITEMS = '*/v1/payroll/pay-items';
const LIST = '/admin/settings/pay-components?tab=allowances';

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const writes: Array<{ method: string; path: string; body: unknown }> = [];
  const spy = http.all('*', async ({ request }) => {
    const text = await request.clone().text();
    if (request.method !== 'GET' && !request.url.endsWith('formula-check')) writes.push({ method: request.method, path: new URL(request.url).pathname, body: text ? JSON.parse(text) : undefined });
    return undefined;
  });
  return { db, writes, client: createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]) };
}

function open(item: string | null, api = setup(), { codes = ['payroll.run.read', 'payroll.component.manage'], locale }: { codes?: string[]; locale?: 'en' } = {}) {
  window.history.replaceState(null, '', item ? `${LIST}&item=${item}` : LIST);
  return { api, ...renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) }) };
}
const address = () => window.location.pathname + window.location.search;
const description = () => screen.findByLabelText(/^الوصف/);
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-item="${code}"]`)!);

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the page of a new allowance', () => {
  it('has an address, a path and a way back, and two cards', async () => {
    open('new');
    expect(await screen.findByRole('region', { name: 'تفاصيل البدل' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'قيمة البدل' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: 'إضافة بدل جديد' })).toBeInTheDocument();
    const path = within(screen.getByRole('navigation', { name: 'الطريق إلى هذه الصفحة' }));
    expect(path.getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual(['/admin/settings', LIST]);
    expect(screen.getByRole('link', { name: 'العودة إلى البدلات' })).toHaveAttribute('href', LIST);
    // The tabs and the cards of the list are not on it.
    expect(screen.queryByRole('link', { name: 'السلف' })).toBeNull();
    expect(document.querySelector('[data-item]')).toBeNull();
  });

  it('is opened from the list, saves once, and the list says it', async () => {
    const { api, user } = open(null);
    await user.click(await screen.findByRole('link', { name: 'إضافة بدلات' }));
    await user.type(await screen.findByLabelText(/^الاسم \(بالعربية\)/), 'بدل  طعام');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Food allowance');
    await user.type(await description(), 'وجبات العمل');
    await user.selectOptions(screen.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'قيمة ثابتة');
    await user.dblClick(screen.getByRole('button', { name: 'إرسال' }));
    const said = await screen.findByText('أُضيف «بدل طعام».');
    await waitFor(() => expect(said.closest('[role="status"]')).toHaveFocus());
    expect(address()).toBe(LIST);
    expect(screen.getByText('Food allowance')).toBeInTheDocument();
    expect(api.writes).toEqual([{ method: 'POST', path: '/v1/payroll/pay-items', body: { kind: 'ALLOWANCE', name_ar: 'بدل طعام', name_en: 'Food allowance', description: 'وجبات العمل' } }]);
    // The message is about that change alone.
    await user.click(row('TRANSPORT').getByRole('link', { name: /^تعديل/ }));
    await user.click(await screen.findByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(row('TRANSPORT').getByRole('link', { name: /^تعديل/ })).toHaveFocus());
    expect(screen.queryByText('أُضيف «بدل طعام».')).toBeNull();
  });
});

describe('the page of an allowance that is there', () => {
  it('asks before typed text is lost to a link or to Back', async () => {
    const { api, user } = open(null);
    await waitFor(() => expect(document.querySelector('[data-item="TRANSPORT"]')).not.toBeNull());
    await user.click(row('TRANSPORT').getByRole('link', { name: /^تعديل/ }));
    await user.type(await description(), 'للمواصلات');
    await user.click(screen.getByRole('link', { name: 'العودة إلى البدلات' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    expect(await description()).toHaveValue('للمواصلات');
    window.history.back();
    await user.click(within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).getByRole('button', { name: 'اخرج بلا حفظ' }));
    await waitFor(() => expect(document.querySelector('[data-item="TRANSPORT"]')).not.toBeNull());
    expect(address()).toBe(LIST);
    expect(api.writes).toEqual([]);
  });

  it('is left by "cancel" without a question', async () => {
    const { user } = open('TRANSPORT');
    await user.type(await description(), 'للمواصلات');
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(address()).toBe(LIST));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks also when only the way of working out was changed', async () => {
    const { user } = open('TRANSPORT');
    await user.selectOptions(await screen.findByRole('combobox', { name: /^يُحسب بناء على/ }), 'معادلة مخصصة');
    await user.click(screen.getByRole('link', { name: 'مكونات الراتب' }));
    expect(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).toBeInTheDocument();
  });

  it('goes back to the list and says so when the item was deleted meanwhile', async () => {
    const api = setup();
    const { data: made } = await api.client.POST('/v1/payroll/pay-items', { body: { kind: 'ALLOWANCE', name_ar: 'بدل طعام', name_en: 'Food allowance' } });
    const { user } = open(made!.code, api);
    await user.type(await description(), 'x');
    const path = { kind: 'ALLOWANCE', code: made!.code } as const;
    expect((await api.client.DELETE('/v1/payroll/pay-items/{kind}/{code}', { params: { path, query: { expected_version: made!.version } } })).response.ok).toBe(true);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/حذف شخص آخر «.+» قبلك/)).toBeInTheDocument();
    expect(address()).toBe(LIST);
  });

  it.each(['BASIC', 'OTHER', 'NOT_THERE'])('says so when %s cannot be changed here', async (code) => {
    open(code);
    expect(await screen.findByText(/لا يوجد بدل بهذا العنوان يمكن تعديله/)).toBeInTheDocument();
    expect(screen.queryByRole('form')).toBeNull();
    expect(screen.getByRole('link', { name: 'العودة إلى البدلات' })).toBeInTheDocument();
  });

  it.each(['new', 'TRANSPORT'])('is not for who only reads: %s', async (item) => {
    const other = setup();
    const api = setup([
      http.get(ITEMS, async () => {
        const { data } = await other.client.GET('/v1/payroll/pay-items', { params: { query: { kind: 'ALLOWANCE' } } });
        return HttpResponse.json({ ...data, may_change: false });
      }),
    ]);
    open(item, api, { codes: ['payroll.run.read'] });
    expect(await screen.findByRole('heading', { name: /صلاحية/ })).toBeInTheDocument();
    expect(screen.queryByRole('form')).toBeNull();
  });

  it('can be tried again when the list cannot be read', async () => {
    let down = true;
    const api = setup([http.get(ITEMS, () => (down ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }) : undefined))]);
    const { user } = open('TRANSPORT', api);
    const again = await screen.findByRole('button', { name: /مرة أخرى|إعادة المحاولة|حاول/ });
    down = false;
    await user.click(again);
    expect(await screen.findByRole('heading', { level: 1, name: 'تعديل بدل النقل' })).toBeInTheDocument();
  });

  it('reads in English', async () => {
    open('TRANSPORT', setup(), { locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Edit Transport allowance' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Allowance details' })).toBeInTheDocument();
    expect(await screen.findByRole('option', { name: 'Fixed value' })).toBeInTheDocument();
  });
});
