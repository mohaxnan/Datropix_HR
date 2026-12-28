import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type EosDb, createEosDb, createEosHandlers, decideSettlement } from '@/mocks/eosHandlers';
import { createCustodyDb } from '@/mocks/custodyHandlers';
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

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage]);
const WITH_PAPER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.custodyAssignmentRead]);

function mockApi(extra: RequestHandler[] = [], { withCustody = false }: { withCustody?: boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  // The custody mock gives employee 1 a laptop (4,500.00) and a phone (2,500.00) not yet returned.
  const custody = withCustody ? createCustodyDb({ people }) : null;
  const db: EosDb = createEosDb({ loans, custody });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createLoansHandlers(loans), ...createEosHandlers(db)]);
  return { client, db, people, loans, custody };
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
    renderScreen(<EosCalculatorPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]) });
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
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]) });
    expect(await screen.findByText('معتمدة')).toBeInTheDocument();
    expect(screen.queryByText('مخالصة مبدئية: لم تُعتمد بعد.')).toBeNull();
    expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
  });
});

describe('EOS settlement — un-returned custody (T-0125)', () => {
  it('refuses to send while custody is unresolved, jumps to it, then charges one item and waives the other', async () => {
    const { client, db, people } = mockApi([], { withCustody: true });
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });

    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(section).toHaveClass('print:hidden');
    const table = within(section).getByRole('table', { name: 'العهد غير المسلّمة ومبلغ الخصم لكل منها' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 2);
    expect(within(table).getByText('4,500.00')).toBeInTheDocument();

    // 409 CUSTODY_OUTSTANDING → a clear Arabic message, focus on the custody section.
    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('لم تُرسل التسوية: لدى الموظف عهد لم تُعالج.');
    const heading = within(section).getByRole('heading', { name: 'العهد غير المسلّمة' });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(db.settlements[0]!.status).toBe('DRAFT');

    // Charge the laptop; the phone is left → a waiver reason is required (10–1000 characters).
    const laptop = within(table).getByRole('textbox', { name: /IT-0001/ });
    await user.type(laptop, '300');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await within(section).findByText('اكتب سبب التنازل عن العهد التي لم تُخصم.')).toBeInTheDocument();
    const reason = within(section).getByLabelText(/سبب التنازل عن العهد غير المخصومة \(1\)/);
    await user.type(reason, 'قصير');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await within(section).findByText('السبب قصير: 10 أحرف على الأقل.')).toBeInTheDocument();
    await user.type(reason, ' — الجوال تالف بسبب حادث عمل موثّق');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await screen.findByText('حُفظت معالجة العهد وأُعيد حساب التسوية.')).toBeInTheDocument();
    expect(db.resolutions.get(draft.id)).toMatchObject({ charges: [{ amount: 30_000 }], reason: expect.stringContaining('حادث عمل') });

    // The deduction line is on the settlement (the part that prints).
    const document = screen.getByRole('article');
    expect(within(document).getByText('خصم العهد غير المسلّمة')).toBeInTheDocument();
    expect(within(document).getAllByText('-300.00').length).toBeGreaterThanOrEqual(1);
    expect(within(document).getByText('عهد غير مسلّمة متنازل عنها (1)')).toBeInTheDocument();
    expect(db.settlements[0]!.net_amount).toBe(draft.net_amount - 30_000);

    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    expect(await screen.findByText('أُرسلت التسوية للاعتماد.')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it.each([
    ['ar', 'أعد الحساب', 'إعادة الحساب', /آخر يوم عمل/, 'هذه التسوية تابعة لحالة إنهاء خدمة: غيّر آخر يوم عمل أو السبب من حالة إنهاء الخدمة، لا من التسوية.'],
    ['en', 'Recalculate', 'Recalculate', /Last working day/, 'This settlement belongs to an exit case: change the last working day or the reason on the exit case, not on the settlement.'],
  ] as const)('a settlement of an exit case keeps its terms: the refusal says where to change them (TERMS_FROM_EXIT_CASE, %s)', async (locale, open, title, dayLabel, sentence) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.fromExitCase.add(draft.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale });
    await user.click(await screen.findByRole('button', { name: open }));
    const terms = await screen.findByRole('dialog', { name: title });
    fireEvent.change(within(terms).getByLabelText(dayLabel), { target: { value: '2026-07-15' } });
    await user.click(within(terms).getByRole('button', { name: open }));
    expect(await within(terms).findByText(sentence)).toBeInTheDocument();
    expect(db.settlements[0]!.last_working_day).toBe('2026-06-30');
    // The same terms recalculate with today's data, as before.
    fireEvent.change(within(terms).getByLabelText(dayLabel), { target: { value: '2026-06-30' } });
    await user.click(within(terms).getByRole('button', { name: open }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it.each([
    [
      'ar',
      'أرسل للاعتماد',
      'أعد الحساب',
      'إعادة الحساب',
      'لم تُرسل التسوية: تغيّر المبلغ بعد تأكيده. أعد الحساب، وراجع المبالغ الجديدة، وأكّدها من جديد، ثم أرسلها للاعتماد.',
      'أُرسلت التسوية للاعتماد.',
    ],
    [
      'en',
      'Send for approval',
      'Recalculate',
      'Recalculate',
      'The settlement was not sent: the amount changed since it was confirmed. Recalculate, check the new amounts, confirm them again, then send it for approval.',
      'The settlement was sent for approval.',
    ],
  ] as const)('amounts that changed after they were confirmed are not sent: the refusal says what to do (CONFIRMATION_OUTDATED, %s)', async (locale, send, recalculate, title, sentence, sent) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.outdatedConfirmation.add(draft.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale });
    await user.click(await screen.findByRole('button', { name: send }));
    expect(await screen.findByRole('alert')).toHaveTextContent(sentence);
    expect(db.settlements[0]!.status).toBe('DRAFT');

    // Recalculated: the sentence goes, and the settlement is sent.
    await user.click(screen.getByRole('button', { name: recalculate }));
    const terms = await screen.findByRole('dialog', { name: title });
    await user.click(within(terms).getByRole('button', { name: recalculate }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await user.click(screen.getByRole('button', { name: send }));
    expect(await screen.findByText(sent)).toBeInTheDocument();
    expect(db.settlements[0]!.status).toBe('PENDING_APPROVAL');
  });

  it('warns when the custody changed after sending (CUSTODY_CHANGED), in English too', async () => {
    const { client, db, people, custody } = mockApi([], { withCustody: true });
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    const ids = draft.custody.map((item) => item.assignment_id);
    await eosApi.resolveCustody(client, draft.id, { charges: ids.map((id) => ({ assignment_id: id, amount: 10_000 })), override_reason: null });
    await eosApi.submit(client, draft.id);
    // The phone is handed back while the settlement waits for approval.
    custody!.assignments.find((item) => item.id === ids[1])!.status = 'RETURNED';
    decideSettlement(db, draft.id, 'APPROVED');
    expect(db.settlements[0]!.status).toBe('DRAFT');

    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect((await screen.findAllByText(/The unreturned custody changed after the settlement was sent/)).length).toBeGreaterThanOrEqual(1);
  });

  it('open attendance differences: the warning leads to his list, for whoever may read payroll (T-0231 1e)', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    db.settlements[0]!.warnings.push('ATTENDANCE_DIFFERENCES_OPEN');
    const first = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.payrollRunRead]), locale: 'en' });
    const link = await screen.findByRole('link', { name: 'Show his open differences' });
    expect(link).toHaveAttribute('href', `/payroll/open-differences?employee=${employee.id}`);
    expect(link.closest('li')).toHaveTextContent(/attendance differences/i);
    first.unmount();
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/attendance differences/i)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Show his open differences' })).toBeNull();
  });

  it('shows the custody read-only once sent, and “none” when nothing is out', async () => {
    const { client, people } = mockApi([], { withCustody: true });
    const none = await draftFor(client, people.employees[3]!.id);
    const { unmount } = renderScreen(<EosSettlementPage id={none.id} />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد عهد غير مسلّمة لدى الموظف.')).toBeInTheDocument();
    unmount();

    const draft = await draftFor(client, people.employees[0]!.id);
    const ids = draft.custody.map((item) => item.assignment_id);
    await eosApi.resolveCustody(client, draft.id, { charges: [{ assignment_id: ids[0]!, amount: 45_000 }], override_reason: 'الجوال مفقود ومُبلّغ عنه رسمياً' });
    await eosApi.submit(client, draft.id);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: WITH_PAPER });
    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(within(section).queryByRole('textbox')).toBeNull();
    expect(within(section).getByText('متنازل عنها')).toBeInTheDocument();
    expect(within(section).getByText('الجوال مفقود ومُبلّغ عنه رسمياً')).toBeInTheDocument();
    // Still with him until the settlement is confirmed: no clearance paper yet (T-0154 B3).
    expect(within(section).queryByRole('button', { name: /إخلاء طرف/ })).toBeNull();
  });

  it('a confirmed settlement closed the custody: the clearance paper can be printed (T-0154 B3)', async () => {
    const { client, db, people } = mockApi([], { withCustody: true });
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements.find((item) => item.id === draft.id)!.status = 'CONFIRMED';
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: WITH_PAPER });
    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(within(section).getByRole('button', { name: /إخلاء طرف العهد/ })).toBeInTheDocument();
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
