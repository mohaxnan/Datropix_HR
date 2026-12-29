import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mayListRoute } from '@/app/routePermissions';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { seedCompanyNames } from '@/mocks/companyNameHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { EntryNamesLink } from './EntryNamesLink';
import { EntryNamesPage } from './EntryNamesPage';
import { PAYROLL_PATHS } from './paths';
import { PayTab } from './PayTab';
import { confirmWith } from './run/runPageTestKit';

// The page of the company's own names, and the entry form that uses them (T-0170).
vi.setConfig({ testTimeout: 30_000 });

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TILL = 'عجز الصندوق';
const CASHIER = 'نقص الكاشير';
const UNIFORM = 'زي العمل';

function setup({ seed = true, extra = [] }: { seed?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  if (seed) seedCompanyNames(db);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const path = { params: { path: { run_id: run.id } } };
  const person = people.employees[0]!;
  return {
    client,
    db,
    run,
    employee: { id: person.id, legal_entity_id: person.legal_entity_id, name: person.full_name_ar, code: person.employee_code },
    /** One deduction with a saved name in this month's run. */
    use: (code: string) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', { ...path, body: { employee_id: person.id, kind: 'DEDUCTION', amount: 5_000, code } }),
    calculate: () => client.POST('/v1/payroll/runs/{run_id}/calculate', path),
  };
}

type Setup = ReturnType<typeof setup>;

async function openPage(api: Setup, locale: 'ar' | 'en' = 'ar') {
  const view = renderScreen(<EntryNamesPage />, { client: api.client, permissions: ALL, locale });
  await screen.findByRole('heading', { level: 2, name: locale === 'ar' ? 'الأسماء الجاهزة' : 'Ready names' });
  return view;
}

const row = (name: string) => screen.getByRole('rowheader', { name: new RegExp(name) }).closest('tr')!;
const nameField = () => within(screen.getByRole('dialog')).getByLabelText(/^الاسم( \*)?$/);

beforeEach(() => window.history.replaceState(null, '', '/'));

describe("the page of the company's names", () => {
  it('lists the names in use with their use, the stopped ones apart, and the ready names', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    const { user } = await openPage(api);
    expect(within(row(TILL)).getByText('Till shortage')).toBeInTheDocument();
    expect(within(row(TILL)).getByRole('cell', { name: '1' })).toBeInTheDocument();
    expect(within(row(CASHIER)).getByText('بلا اسم إنجليزي')).toBeInTheDocument();
    expect(screen.queryByRole('rowheader', { name: new RegExp(UNIFORM) })).toBeNull();
    expect(within(screen.getByRole('list', { name: 'الاستقطاعات' })).getAllByRole('listitem')).toHaveLength(6);

    await user.click(screen.getByRole('button', { name: 'موقوفة (1)' }));
    expect(within(row(UNIFORM)).getByRole('button', { name: `أعد استخدامه ${UNIFORM}` })).toBeInTheDocument();
    // A spelling variant finds the name, and the other list says how many it holds.
    await user.type(screen.getByRole('searchbox', { name: 'ابحث عن اسم' }), 'عَجز');
    expect(screen.getByText(/لا اسم يطابق البحث/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'مستخدمة (1)' }));
    expect(row(TILL)).toBeInTheDocument();
  });

  it('changes a name: says before what stays, then the open run has the new name and must be calculated again', async () => {
    const api = setup();
    await api.use('NAME_DEMO2');
    await api.calculate();
    const { user } = await openPage(api);
    await user.click(within(row(CASHIER)).getByRole('button', { name: /^عدّل الاسم/ }));
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText(/المقفلة وقسائمها تبقى بالاسم القديم/)).toBeInTheDocument();
    expect(within(dialog).getByText(/نوع هذا الاسم: استقطاع/)).toBeInTheDocument();
    await user.clear(nameField());
    await user.type(nameField(), 'فرق الكاشير');
    await user.type(within(dialog).getByLabelText(/الاسم بالإنجليزية/), 'Cashier difference');
    await user.click(within(dialog).getByRole('button', { name: 'احفظ الاسم' }));
    const done = await screen.findByText(/حُفظ الاسم «فرق الكاشير»/);
    expect(done).toHaveTextContent('فأعد حسابه');
    await waitFor(() => expect(done.closest('[role="status"]')).toHaveFocus());
    expect(within(row('فرق الكاشير')).getByText('Cashier difference')).toBeInTheDocument();
    expect(api.db.entries[0]).toMatchObject({ name_ar: 'فرق الكاشير', amount: 5_000 });
    expect(api.run.needs_recalculation).toBe(true);
  });

  it('sends only what changed, and nothing when nothing did', async () => {
    const sent: unknown[] = [];
    const spy = http.patch('*/v1/payroll/company-entry-names/:code', async ({ request }) => {
      sent.push(await request.clone().json());
      return undefined;
    });
    const api = setup({ extra: [spy] });
    const { user } = await openPage(api);
    await user.click(within(row(TILL)).getByRole('button', { name: /^عدّل الاسم/ }));
    await user.click(screen.getByRole('button', { name: 'احفظ الاسم' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(sent).toEqual([]);
    await user.click(within(row(TILL)).getByRole('button', { name: /^عدّل الاسم/ }));
    await user.clear(screen.getByLabelText(/الاسم بالإنجليزية/));
    await user.click(screen.getByRole('button', { name: 'احفظ الاسم' }));
    await screen.findByText(`حُفظ «${TILL}».`);
    expect(sent).toEqual([{ name_en: '' }]);
    expect(api.db.entryNames[0]!.name_en).toBeNull();
  });

  it('refuses under the field: empty, a calculated name, a ready name', async () => {
    const api = setup();
    const { user } = await openPage(api);
    await user.click(within(row(TILL)).getByRole('button', { name: /^عدّل الاسم/ }));
    const save = screen.getByRole('button', { name: 'احفظ الاسم' });
    await user.clear(nameField());
    await user.click(save);
    expect(await screen.findByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.type(nameField(), 'غياب');
    await user.click(save);
    expect(await screen.findByText(/هذا اسم بند يحسبه النظام بنفسه/)).toBeInTheDocument();
    await user.clear(nameField());
    await user.type(nameField(), 'مخالفة مرورية');
    await user.click(save);
    expect(await screen.findByText(/من الأسماء الجاهزة لكل الشركات/)).toBeInTheDocument();
    expect(api.db.entryNames[0]!.name_ar).toBe(TILL);
  });

  it('a name that another one has already: says that changing joins nothing, and leads to joining', async () => {
    const api = setup();
    const { user } = await openPage(api);
    await user.click(within(row(CASHIER)).getByRole('button', { name: /^عدّل الاسم/ }));
    await user.clear(nameField());
    await user.type(nameField(), UNIFORM);
    await user.click(screen.getByRole('button', { name: 'احفظ الاسم' }));
    expect(await screen.findByText(/الاسم الآخر موقوف/)).toBeInTheDocument();
    await user.clear(nameField());
    await user.type(nameField(), TILL);
    await user.click(screen.getByRole('button', { name: 'احفظ الاسم' }));
    expect(await screen.findByText(/التعديل لا يدمجهما/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: `ادمجه في «${TILL}»` }));
    expect(await screen.findByRole('dialog', { name: `ادمج «${CASHIER}» في اسم آخر` })).toBeInTheDocument();
    expect(screen.getByLabelText(/الاسم الذي يبقى/)).toHaveValue('NAME_DEMO1');
    expect(api.db.entryNames.every((name) => !name.joined_into)).toBe(true);
  });

  it('stops a used name after saying what stays, and uses it again', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    const { user } = await openPage(api);
    await user.click(within(row(TILL)).getByRole('button', { name: /^أوقف الاسم/ }));
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText(/عددها 1\) تبقى بمبالغها/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'لا، أبقه' }));
    expect(row(TILL)).toBeInTheDocument();
    await user.click(within(row(TILL)).getByRole('button', { name: /^أوقف الاسم/ }));
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'أوقف الاسم' }));
    await screen.findByText(new RegExp(`أُوقف الاسم «${TILL}»`));
    expect(api.db.entries).toHaveLength(1);
    expect(api.run.needs_recalculation).toBe(false);
    await user.click(screen.getByRole('button', { name: 'موقوفة (2)' }));
    await user.click(within(row(TILL)).getByRole('button', { name: /^أعد استخدامه/ }));
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'أعد استخدامه' }));
    await screen.findByText(/إلى الاستخدام/);
    expect(api.db.entryNames[0]!.stopped_at).toBeNull();
  });

  it('a stop without an answer keeps the dialog and says so; a company without names is told where they come from', async () => {
    const failing = setup({ extra: [http.patch('*/v1/payroll/company-entry-names/:code', () => HttpResponse.error())] });
    const { user, unmount } = await openPage(failing);
    await user.click(within(row(TILL)).getByRole('button', { name: /^أوقف الاسم/ }));
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'أوقف الاسم' }));
    expect(await within(screen.getByRole('dialog')).findByRole('alert')).toBeInTheDocument();
    unmount();
    await openPage(setup({ seed: false }));
    expect(screen.getByText('لم تكتب شركتك أي اسم بعد')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'افتح مسيرات الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.runs);
  });

  it('shows the denied state, and the menu lists the page only for who may change runs', async () => {
    const denied = http.get('*/v1/payroll/company-entry-names', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'mock', request_id: 'r', details: [] } }, { status: 403 }),
    );
    renderScreen(<EntryNamesPage />, { client: setup({ extra: [denied] }).client, permissions: ALL });
    expect((await screen.findAllByText(/صلاحية/)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('searchbox')).toBeNull();
    expect(mayListRoute(PAYROLL_PATHS.names, (code) => code === PERMISSION.payrollRunRead)).toBe(false);
    expect(mayListRoute(PAYROLL_PATHS.names, (code) => code === PERMISSION.payrollRunManage)).toBe(true);
  });

  it('reads in English', async () => {
    const { user } = await openPage(setup(), 'en');
    expect(screen.getByRole('heading', { level: 1, name: 'Addition and deduction names' })).toBeInTheDocument();
    await user.click(within(row(TILL)).getByRole('button', { name: /^Stop name/ }));
    expect(screen.getByText('What stays the same')).toBeInTheDocument();
  });
});

describe('the entry form and the names', () => {
  it('offers the page of the names only to whoever may open it', () => {
    const api = setup();
    const without = renderScreen(<EntryNamesLink />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    expect(screen.queryByRole('link')).toBeNull();
    without.unmount();
    renderScreen(<EntryNamesLink />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunManage]) });
    expect(screen.getByRole('link')).toHaveAttribute('href', PAYROLL_PATHS.names);
  });

  async function openForm(api: Setup) {
    const view = renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: ALL });
    await view.user.click(await screen.findByRole('button', { name: 'إضافة استقطاع' }));
    const dialog = await screen.findByRole('dialog');
    await within(dialog).findByText(/ · مسودة$/);
    return { ...view, dialog, type: within(dialog).getByRole('combobox', { name: /^النوع/ }) };
  }

  it("offers the company's names first, then the ready ones, and links to the page in a new window", async () => {
    const { user, dialog, type } = await openForm(setup());
    await user.click(type);
    await within(dialog).findByRole('option', { name: new RegExp(TILL) });
    const offered = within(within(dialog).getByRole('listbox')).getAllByRole('option').map((option) => option.textContent);
    expect(offered).toHaveLength(8);
    expect(offered.slice(0, 2).every((text) => text?.includes('اسم محفوظ'))).toBe(true);
    expect(offered.slice(2).some((text) => text?.includes('اسم محفوظ'))).toBe(false);
    const link = within(dialog).getByRole('link', { name: /عدّل أسماء شركتك أو أوقفها/ });
    expect(link).toHaveAttribute('href', PAYROLL_PATHS.names);
    expect(link).toHaveAttribute('target', '_blank');
  });

  it('a stopped name is refused under the field; back from the page it is offered again', async () => {
    const api = setup();
    const { user, dialog, type } = await openForm(api);
    await user.type(type, UNIFORM);
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '50');
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/أوقفت شركتك هذا الاسم/)).toBeInTheDocument();
    expect(type).toHaveValue(UNIFORM);
    expect(api.db.entries).toHaveLength(0);
    api.db.entryNames.find((name) => name.name_ar === UNIFORM)!.stopped_at = null;
    document.dispatchEvent(new Event('visibilitychange'));
    await waitFor(() => expect(within(dialog).queryByText(/^اسم جديد/)).toBeNull());
    await confirmWith(user, within(dialog), /^احفظ/);
    await waitFor(() => expect(api.db.entries).toHaveLength(1));
    expect(api.db.entries[0]!.code).toBe('NAME_DEMO4');
  });
});
