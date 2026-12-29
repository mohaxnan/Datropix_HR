import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { seedCompanyNames } from '@/mocks/companyNameHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { EntryNamesPage } from './EntryNamesPage';
import { basisPatch } from './NameBasis';
import { PayrollRunPage } from './PayrollRunPage';
import type { EntryLegalWarning, RunEntryInput } from './payrollTypes';
import { confirmWith, openNotes } from './run/runPageTestKit';

// Joining two names, the legal basis of a deduction name, and the hints in the run (T-0170 server part 3).
vi.setConfig({ testTimeout: 30_000 });

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TILL = 'عجز الصندوق';
const CASHIER = 'نقص الكاشير';
const JOIN = '*/v1/payroll/company-entry-names/:code/join';
const PATCH = '*/v1/payroll/company-entry-names/:code';

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  seedCompanyNames(db);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const path = { params: { path: { run_id: run.id } } };
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  return {
    client,
    db,
    run,
    paid,
    add: (body: Partial<RunEntryInput>, index = 0) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', { ...path, body: { employee_id: paid[index]!.id, kind: 'DEDUCTION', amount: 5_000, ...body } }),
    calculate: () => client.POST('/v1/payroll/runs/{run_id}/calculate', path),
  };
}
type Setup = ReturnType<typeof setup>;

async function openNames(api: Setup, locale: 'ar' | 'en' = 'ar') {
  const view = renderScreen(<EntryNamesPage />, { client: api.client, permissions: ALL, locale });
  await screen.findAllByRole('rowheader', undefined, { timeout: 10_000 });
  return view;
}
const row = (name: string) => screen.getByRole('rowheader', { name: new RegExp(`^${name}`) }).closest('tr')!;
const dialog = () => within(screen.getByRole('dialog'));

async function openJoin(api: Setup) {
  const view = await openNames(api);
  await view.user.click(within(row(CASHIER)).getByRole('button', { name: /^ادمجه في اسم آخر/ }));
  return view;
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('joining two names', () => {
  it('needs the name that stays, shows what would happen, and joins for good', async () => {
    const api = setup();
    await api.add({ code: 'NAME_DEMO2' });
    await api.add({ code: 'NAME_DEMO1', amount: 7_000 });
    await api.add({ code: 'NAME_DEMO2' }, 1);
    await api.calculate();
    const { user } = await openJoin(api);
    // Only names of the same kind that are in use.
    expect(dialog().getAllByRole('option').map((option) => option.textContent)).toEqual(['اختر الاسم', `${TILL} (Till shortage)`]);
    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    expect(dialog().getByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.selectOptions(dialog().getByLabelText(/الاسم الذي يبقى/), 'NAME_DEMO1');
    const preview = within(await dialog().findByRole('region', { name: 'ما سيحدث عند الدمج' }));
    expect(preview.getByText(`البنود التي تنتقل إلى الاسم «${TILL}» في المسيرات المفتوحة: 2.`)).toBeInTheDocument();
    expect(preview.getByText(/تحتاج إعادة حساب قبل إرسالها: 1/)).toBeInTheDocument();
    expect(preview.getByText('موظفون لديهم الاسمان معًا: 1')).toBeInTheDocument();
    expect(preview.getByText(/ربما أُدخل له البند مرتين/)).toBeInTheDocument();
    expect(preview.getByText('لا يمكن التراجع عن الدمج.')).toBeInTheDocument();
    expect(api.db.entryNames[1]!.joined_into).toBeUndefined();

    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    expect(await screen.findByText(/اسمًا واحدًا/)).toHaveTextContent('(عددها 1)');
    expect(api.db.entries.map((entry) => [entry.code, entry.amount])).toEqual([['NAME_DEMO1', 5_000], ['NAME_DEMO1', 7_000], ['NAME_DEMO1', 5_000]]);
    expect(api.run.needs_recalculation).toBe(true);
    // The joined name says where it went, and offers nothing more.
    await user.click(screen.getByRole('button', { name: 'موقوفة (2)' }));
    expect(within(row(CASHIER)).getByText(`دُمج في «${TILL}»`)).toBeInTheDocument();
    expect(within(row(CASHIER)).queryByRole('button')).toBeNull();
  });

  it('shows the effect again when it changed meanwhile, and joins nothing before that was seen', async () => {
    const api = setup();
    await api.add({ code: 'NAME_DEMO2' });
    const { user } = await openJoin(api);
    await user.selectOptions(dialog().getByLabelText(/الاسم الذي يبقى/), 'NAME_DEMO1');
    await dialog().findByText(/المفتوحة: 1/);
    await api.add({ code: 'NAME_DEMO2' }, 1);
    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    expect(await dialog().findByText(/فلم يُدمج شيء/)).toBeInTheDocument();
    expect(await dialog().findByText(/المفتوحة: 2/)).toBeInTheDocument();
    expect(api.db.entryNames[1]!.joined_into).toBeUndefined();
    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    await screen.findByText(/اسمًا واحدًا/);
    expect(api.db.entryNames[1]!.joined_into).toBe('NAME_DEMO1');
  });

  it('a lost answer: says that it does not know, and pressing again does nothing twice', async () => {
    let lose = true;
    const api: Setup = setup([
      http.post(JOIN, async ({ request }) => {
        if (!lose) return undefined;
        lose = false;
        const { into, check } = (await request.clone().json()) as { into: string; check: string };
        await createMockApiClient(createPayrollHandlers(api.db)).POST('/v1/payroll/company-entry-names/{code}/join', {
          params: { path: { code: 'NAME_DEMO2' } },
          body: { into, check },
        });
        return HttpResponse.error();
      }),
    ]);
    const { user } = await openJoin(api);
    await user.selectOptions(dialog().getByLabelText(/الاسم الذي يبقى/), 'NAME_DEMO1');
    await dialog().findByText('لا يمكن التراجع عن الدمج.');
    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    expect(await dialog().findByText(/لا نعرف هل دُمج الاسمان/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'ادمج الاسمين نهائيًا' }));
    expect(await screen.findByText(/اسمًا واحدًا/)).toBeInTheDocument();
  });

  it('one of the names was joined elsewhere: there is nothing to confirm, and the list is read again', async () => {
    const api = setup();
    const { user } = await openJoin(api);
    api.db.entryNames[1]!.joined_into = 'NAME_DEMO1';
    api.db.entryNames[1]!.stopped_at = '2026-12-01T07:00:00Z';
    await user.selectOptions(dialog().getByLabelText(/الاسم الذي يبقى/), 'NAME_DEMO1');
    expect(await dialog().findByText(/تغيّر أحد الاسمين/)).toBeInTheDocument();
    expect(dialog().queryByRole('button', { name: 'ادمج الاسمين نهائيًا' })).toBeNull();
    await user.click(dialog().getByRole('button', { name: 'لا، أبقهما اسمين' }));
    expect(await screen.findByRole('button', { name: 'موقوفة (2)' })).toBeInTheDocument();
  });

  it('an addition that is the only one of its kind has nothing to be joined into', async () => {
    await openNames(setup(), 'en');
    expect(within(row('بدل مناسبة')).queryByRole('button', { name: /^Join/ })).toBeNull();
    expect(within(row(TILL)).getByRole('button', { name: /^Join into another name/ })).toBeInTheDocument();
  });
});

describe('the legal basis of a deduction', () => {
  it('is a choice with one sentence each and a note; nothing is required, and no run is touched', async () => {
    const sent: unknown[] = [];
    const api = setup([
      http.patch(PATCH, async ({ request }) => {
        sent.push(await request.clone().json());
        return undefined;
      }),
    ]);
    await api.add({ code: 'NAME_DEMO1' });
    const { user } = await openNames(api);
    expect(within(row(TILL)).getByText('لم يُسجَّل سند')).toBeInTheDocument();
    expect(within(row('بدل مناسبة')).queryByText(/سند/)).toBeNull();
    await user.click(within(row(TILL)).getByRole('button', { name: /^عدّل الاسم/ }));
    expect(dialog().queryByLabelText(/ملاحظة على السند/)).toBeNull();
    await user.selectOptions(dialog().getByLabelText(/السند النظامي للاستقطاع/), 'COURT_ORDER');
    expect(dialog().getByText('دين على الموظف صدر به حكم قضائي.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/ملاحظة على السند/), 'حكم رقم 1');
    await user.click(dialog().getByRole('button', { name: 'احفظ الاسم' }));
    // Nothing that a run shows has changed: no word about calculating again.
    expect(await screen.findByText(`حُفظ «${TILL}».`)).toBeInTheDocument();
    expect(within(row(TILL)).getByText('السند: حكم قضائي')).toBeInTheDocument();
    await user.click(within(row(TILL)).getByRole('button', { name: /^عدّل الاسم/ }));
    await user.selectOptions(dialog().getByLabelText(/السند النظامي للاستقطاع/), '');
    await user.click(dialog().getByRole('button', { name: 'احفظ الاسم' }));
    await waitFor(() => expect(within(row(TILL)).getByText('لم يُسجَّل سند')).toBeInTheDocument());
    expect(sent).toEqual([{ legal_basis: 'COURT_ORDER', legal_basis_note: 'حكم رقم 1' }, { legal_basis: null }]);
    expect(api.run.needs_recalculation).toBe(false);
  });

  it('sends only what changed', () => {
    const name = { legal_basis: 'COURT_ORDER', legal_basis_note: 'x' } as Parameters<typeof basisPatch>[0];
    expect(basisPatch(name, { basis: 'COURT_ORDER', note: 'x ' })).toEqual({});
    expect(basisPatch(name, { basis: 'COURT_ORDER', note: '' })).toEqual({ legal_basis_note: '' });
    expect(basisPatch({ ...name, legal_basis: null, legal_basis_note: null }, { basis: '', note: 'left over' })).toEqual({});
  });
});

describe('the hints in the run', () => {
  const open = async (api: Setup) => {
    const view = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL });
    return view;
  };

  it('one quiet line of the notes leads to the entries; a recorded basis and a deleted entry take their hint away', async () => {
    const api = setup();
    await api.add({ code: 'NAME_DEMO1' });
    await api.add({ code: 'NAME_DEMO2' }, 1);
    api.db.entryNames[1]!.legal_basis = 'WRITTEN_CONSENT';
    const { user } = await open(api);
    const line = await (await openNotes(user)).findByText(/استقطاعان يستحقان التأكد/);
    expect(line).toHaveTextContent('تذكير فقط، ولا يوقف المسير');
    expect(line.closest('[role="alert"]')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'اعرض البنود' }));
    const table = within(await screen.findByRole('table'));
    const basis = table.getByText(/لم يُسجَّل سند نظامي لهذا الاسم/);
    expect(basis.closest('.text-danger-fg, .text-warning-fg, [role="alert"]')).toBeNull();
    expect(table.getByRole('link', { name: /سجّل السند/ })).toHaveAttribute('href', '/payroll/names');
    expect(table.getByText(/ولا يوجد ملف يُفتح على هذا البند/)).toBeInTheDocument();
    // Nothing is stopped: the run can be calculated.
    expect(screen.getAllByRole('button', { name: 'احسب المسير' })[0]).toBeEnabled();

    api.db.entryNames[0]!.legal_basis = 'STATUTORY';
    await user.click(table.getAllByRole('button', { name: /^حذف/ })[1]!);
    await confirmWith(user, within(await screen.findByRole('dialog')), 'حذف');
    await waitFor(() => expect(screen.queryByText(/للتأكد/)).toBeNull());
    expect(screen.queryByText(/يستحق/)).toBeNull();
    expect(api.db.entries).toHaveLength(1);
  });

  it('the three limits say the amount, the limit and the article, and court debts leave room for the judgment', async () => {
    const gaps = ['LOAN_ABOVE_TENTH', 'COURT_DEBT_ABOVE_QUARTER', 'DAMAGE_ABOVE_FIVE_DAYS', 'SOMETHING_NEW'];
    const api: Setup = setup([
      http.get('*/v1/payroll/runs/:runId/entries', () =>
        HttpResponse.json({
          items: api.db.entries,
          legal_warnings: api.db.entries.map((entry, index) => ({ entry_id: entry.id, gap: gaps[index], amount: 120_000, limit: 80_050 }) as EntryLegalWarning),
        }),
      ),
    ]);
    for (const index of [0, 1, 2, 0]) await api.add({ code: 'NAME_DEMO1', amount: 1_000 + index, note: `n${index}` }, index);
    const { user } = await open(api);
    await openNotes(user);
    await user.click(await screen.findByRole('button', { name: 'اعرض البنود' }));
    const hints = within(await screen.findByRole('table')).getAllByText(/^للتأكد/).map((hint) => hint.textContent);
    expect(hints).toHaveLength(3);
    for (const hint of hints) {
      expect(hint).toContain('1,200.00');
      expect(hint).toContain('800.50');
    }
    expect(hints[0]).toContain('المادة 92');
    expect(hints[1]).toContain('إلا إذا نص الحكم على غير ذلك');
    expect(hints[2]).toContain('المادة 91');
  });
});
