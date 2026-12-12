import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type EosDb, createEosDb, createEosHandlers, decideSettlement } from '@/mocks/eosHandlers';
import { createLoansDb, createLoansHandlers, outstandingFor } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { formatSar } from '@/modules/payroll/payrollModel';
import { renderScreen } from '@/test/fakeApi';
import { eosApi } from './eosApi';
import { EosCalculatorPage } from './EosCalculatorPage';
import { EosSettlementPage } from './EosSettlementPage';
import { EosSettlementsPage } from './EosSettlementsPage';
import { EOS_PATHS } from './paths';

// Screen flows with many mocked calls: more than the 5 s default on a busy machine.
vi.setConfig({ testTimeout: 20_000 });

const ALL = grantedPermissions([PERMISSION.eosRead, PERMISSION.eosManage]);

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  const db: EosDb = createEosDb({ loans });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createLoansHandlers(loans), ...createEosHandlers(db)]);
  return { client, db, people, loans };
}

async function draftFor(client: ReturnType<typeof mockApi>['client'], employeeId: string, type: 'RESIGNATION' | 'CONTRACT_END' = 'RESIGNATION') {
  const created = await eosApi.create(client, { employee_id: employeeId, termination_type: type, last_working_day: '2026-06-30' });
  return created.data!;
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('EOS calculator', () => {
  it('checks the fields, then maps the server refusal for a day before hire', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<EosCalculatorPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Calculate and save draft' }));
    expect(await screen.findByText('Check the highlighted fields and try again.')).toBeInTheDocument();
    expect(screen.getAllByText('This field is required.')).toHaveLength(3);

    const employee = people.employees[0]!;
    await waitFor(() => expect(screen.getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(screen.getByLabelText(/^Employee/), employee.id);
    await user.selectOptions(screen.getByLabelText(/Reason the employment ends/), 'RESIGNATION');
    expect(screen.getByText(/Article 85: nothing under 2 years/)).toBeInTheDocument();
    await user.type(screen.getByLabelText(/Last working day/), '2019-12-31');
    await user.click(screen.getByRole('button', { name: 'Calculate and save draft' }));
    expect(await screen.findByText("The last working day is before the employee's start date.")).toBeInTheDocument();
  });

  it('saves a draft in Arabic and opens it; a second one for the same employee is refused', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    window.history.replaceState(null, '', `${EOS_PATHS.calculator}?employee=${employee.id}`);
    const { user, unmount } = renderScreen(<EosCalculatorPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'حاسبة نهاية الخدمة' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText(/^الموظف/)).toHaveValue(employee.id));
    await user.selectOptions(screen.getByLabelText(/سبب انتهاء العلاقة/), 'RESIGNATION');
    await user.type(screen.getByLabelText(/آخر يوم عمل/), '2026-06-30');
    await user.click(screen.getByRole('button', { name: 'احسب واحفظ مسودة' }));
    await waitFor(() => expect(db.settlements).toHaveLength(1));
    expect(db.settlements[0]).toMatchObject({ status: 'DRAFT', termination_type: 'RESIGNATION', last_working_day: '2026-06-30' });
    expect(`${window.location.pathname}${window.location.search}`).toBe(`${EOS_PATHS.settlement(db.settlements[0]!.id)}?new=1`);
    unmount();

    window.history.replaceState(null, '', `${EOS_PATHS.calculator}?employee=${employee.id}`);
    renderScreen(<EosCalculatorPage />, { client, permissions: ALL });
    await waitFor(() => expect(screen.getByLabelText(/^الموظف/)).toHaveValue(employee.id));
    await user.selectOptions(screen.getByLabelText(/سبب انتهاء العلاقة/), 'CONTRACT_END');
    await user.type(screen.getByLabelText(/آخر يوم عمل/), '2026-06-30');
    await user.click(screen.getByRole('button', { name: 'احسب واحفظ مسودة' }));
    expect(await screen.findByText(/لدى هذا الموظف تسوية مسودة/)).toBeInTheDocument();
  });

  it('is denied without the manage permission', async () => {
    const { client } = mockApi();
    renderScreen(<EosCalculatorPage />, { client, permissions: grantedPermissions([PERMISSION.eosRead]) });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});

describe('EOS settlement', () => {
  it('shows the breakdown and the printable settlement, recalculates with new terms, sends for approval, prints', async () => {
    const { client, db, people, loans } = mockApi();
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    window.history.replaceState(null, '', `${EOS_PATHS.settlement(draft.id)}?new=1`);
    const print = vi.spyOn(window, 'print').mockImplementation(() => undefined);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });

    expect(await screen.findByRole('heading', { level: 1, name: 'مخالصة نهائية ومستحقات نهاية الخدمة' })).toBeInTheDocument();
    expect(screen.getByText('حُفظت التسوية مسودة.')).toBeInTheDocument();
    expect(screen.getByText('مخالصة مبدئية: لم تُعتمد بعد.')).toBeInTheDocument();
    expect(screen.getByText('شركة المثال للتجارة')).toBeInTheDocument();
    expect(screen.getByText(new RegExp(`أقر أنا ${employee.full_name_ar}`))).toBeInTheDocument();
    // Resignation after 6+ years: two thirds; the open loan is deducted.
    expect(screen.getByText('ثلثا المكافأة')).toBeInTheDocument();
    const periods = screen.getByRole('table', { name: 'المكافأة حسب فترات الخدمة' });
    expect(within(periods).getByRole('rowheader', { name: /السنوات الخمس الأولى/ })).toBeInTheDocument();
    expect(within(periods).getByText('5.000')).toBeInTheDocument();
    const loan = outstandingFor(loans, employee.id);
    expect(loan).toBeGreaterThan(0);
    expect(screen.getByText(`-${formatSar(loan)}`)).toBeInTheDocument();
    expect(screen.getByText(formatSar(draft.net_amount))).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    const terms = await screen.findByRole('dialog', { name: 'إعادة الحساب' });
    await user.selectOptions(within(terms).getByLabelText(/سبب انتهاء العلاقة/), 'EMPLOYER_TERMINATION');
    await user.click(within(terms).getByRole('button', { name: 'أعد الحساب' }));
    expect(await screen.findByText('أُعيد الحساب ببيانات اليوم.')).toBeInTheDocument();
    expect(screen.getByText('المكافأة كاملة')).toBeInTheDocument();
    expect(db.settlements[0]!.termination_type).toBe('EMPLOYER_TERMINATION');

    await user.click(screen.getByRole('button', { name: 'طباعة' }));
    expect(print).toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    expect(await screen.findByText('أُرسلت التسوية للاعتماد.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'افتح طلب الاعتماد' })).toHaveAttribute('href', `/requests/${db.settlements[0]!.approval_request_id}`);
    expect(screen.queryByRole('button', { name: 'أرسل للاعتماد' })).toBeNull();
  });

  it('cancels a draft after a confirm', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Cancel draft' }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel this draft?' });
    await user.click(within(dialog).getByRole('button', { name: 'Yes, cancel' }));
    expect(await screen.findByText('The draft was cancelled.')).toBeInTheDocument();
    expect(db.settlements[0]!.status).toBe('CANCELLED');
    expect(screen.queryByRole('button', { name: 'Send for approval' })).toBeNull();
  });

  it('shows a negative net as what the employee owes, and a confirmed one without the draft banner', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements[0]!.net_amount = -12_345;
    const { unmount } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('The employee still owes')).toBeInTheDocument();
    expect(screen.getByText('123.45')).toBeInTheDocument();
    unmount();
    await eosApi.submit(client, draft.id);
    decideSettlement(db, draft.id, 'APPROVED');
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.eosRead]) });
    expect(await screen.findByText('معتمدة')).toBeInTheDocument();
    expect(screen.queryByText('مخالصة مبدئية: لم تُعتمد بعد.')).toBeNull();
    expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
  });
});

describe('EOS settlements list', () => {
  it('shows the empty state, then the saved settlements with a status filter', async () => {
    const { client, people } = mockApi();
    const first = renderScreen(<EosSettlementsPage />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد تسويات بعد')).toBeInTheDocument();
    first.unmount();

    await draftFor(client, people.employees[1]!.id, 'CONTRACT_END');
    const { user } = renderScreen(<EosSettlementsPage />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'تسويات نهاية الخدمة' });
    expect(within(table).getByText('انتهاء مدة العقد')).toBeInTheDocument();
    expect(within(table).getByText('مسودة')).toBeInTheDocument();
    expect(await within(table).findByRole('link', { name: people.employees[1]!.full_name_ar })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'معتمدة' }));
    expect(await screen.findByText('لا توجد تسويات بهذه الحالة')).toBeInTheDocument();
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/eos/settlements', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    renderScreen(<EosSettlementsPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});
