import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { seedSkipItems, skipMockOf, skipRun } from '@/mocks/payrollSkipHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { payrollApi } from '../payrollApi';
import { openNotes, runAction, runActions } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const READ = [PERMISSION.payrollRunRead, PERMISSION.employeeRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const BUTTON = 'تخطّي هذا الشهر';
const CONFIRM = 'تخطَّ الشهر';
const REASON = /سبب التخطّي/;
const WHY = 'دُفعت رواتب هذا الشهر من النظام السابق قبل التشغيل';
const NOT_ADDED = 'أجر الشهر المتخطّى لا يُضاف إلى المسير التالي.';
const UNDO = 'التراجع عن التخطّي';
const UNDO_CONFIRM = 'تراجع عن التخطّي';
const PAGE = 'هذا الشهر متخطّى: ليس له مسير رواتب';
const LATER = 2_000;
const CLOSE_PENALTY = /^أغلق هذا البند ?جزاء/;
const CLOSE_LOAN = /^أغلق هذا البند ?قسط سلفة/;

function setup({ extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people });
  const draft = payroll.runs.find(({ status }) => status === 'DRAFT')!;
  const locked = payroll.runs.find(({ status }) => status === 'LOCKED')!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, people, draft, locked };
}

async function openPage(api: ReturnType<typeof setup>, runId = api.draft.id, permissions = HR) {
  const view = renderScreen(<PayrollRunPage runId={runId} />, { client: api.client, permissions });
  await screen.findByRole('heading', { level: 1 });
  return view;
}

async function openDialog(api: ReturnType<typeof setup>) {
  const { user } = await openPage(api);
  await runAction(user, BUTTON);
  return { user, dialog: within(await screen.findByRole('dialog', {}, { timeout: LATER })) };
}

const refusal = (path: 'skip' | 'unskip', details: Array<{ field: string; code: string }>) =>
  http.post(`*/v1/payroll/runs/:runId/${path}`, () =>
    HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details } }, { status: 409 }),
  );

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

describe('skipping a payroll month (T-0244 S5)', () => {
  it('is offered on an open run never sent, and only with payroll.run.manage', async () => {
    const api = setup();
    const first = await openPage(api, api.draft.id, grantedPermissions(READ));
    expect(await runActions(first.user)).not.toContain(BUTTON);
    first.unmount();

    const second = await openPage(api, api.locked.id);
    expect(await runActions(second.user)).not.toContain(BUTTON);
    second.unmount();

    const third = await openPage(api);
    expect(await runActions(third.user)).toContain(BUTTON);
  });

  it('says what happens and that the wage is not added later, asks for a reason, and the page shows the skipped month', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    expect(dialog.getByText(NOT_ADDED)).toBeInTheDocument();
    expect(dialog.getByText(/ينتقل قسط السلفة المستحق في هذا الشهر إلى شهر واحد/)).toBeInTheDocument();
    expect(dialog.getByText(/ولو لموظف واحد/)).toBeInTheDocument();
    // 0105: the next run takes the attendance differences of a skipped month too.
    expect(dialog.getByText(/وفروقات الحضور التي أخذها حساب هذا المسير تعود إلى الانتظار، ويأخذها المسير التالي/)).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('اكتب سبب التخطّي.')).toBeInTheDocument();
    await user.type(dialog.getByRole('textbox', { name: REASON }), 'قصير');
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('السبب قصير: اكتب 10 أحرف على الأقل.')).toBeInTheDocument();
    expect(api.draft.status).toBe('DRAFT');

    await user.clear(dialog.getByRole('textbox', { name: REASON }));
    await user.type(dialog.getByRole('textbox', { name: REASON }), `  ${WHY} `);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));

    expect(await screen.findByText('تم تخطّي الشهر. أجره لا يُضاف إلى المسير التالي.')).toBeInTheDocument();
    expect(api.draft).toMatchObject({ status: 'SKIPPED', skip_reason: WHY });
    expect(screen.queryByRole('dialog')).toBeNull();
    const skipped = within(await screen.findByRole('region', { name: PAGE }, { timeout: LATER }));
    expect(skipped.getByText(WHY)).toBeInTheDocument();
    expect(skipped.getByText(NOT_ADDED)).toBeInTheDocument();
    expect(screen.getAllByText('متخطّى').length).toBeGreaterThan(0);
    expect(await runActions(user)).toEqual([]);
    // Only what the month is: no totals, no tabs, no steps (u831-6).
    expect(screen.queryByRole('group', { name: 'أقسام المسير' })).toBeNull();
    expect(screen.queryByRole('list', { name: 'مراحل المسير' })).toBeNull();
    expect(screen.queryByText(/احسب المسير/)).toBeNull();
  });

  it('a run with entries is refused by the mock: the sentence takes the focus, and nothing more can be sent', async () => {
    const api = setup();
    const entry = (await payrollApi.addEntry(api.client, api.draft.id, { employee_id: api.people.employees[0]!.id, kind: 'ADDITION', code: 'BONUS', amount: 10_000, note: 'x' })).data;
    expect(entry).toBeTruthy();
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    const alert = await dialog.findByRole('alert');
    expect(within(alert).getByText(/احذفها أولًا ثم تخطَّ الشهر/)).toBeInTheDocument();
    await waitFor(() => expect(alert.closest('[tabindex="-1"]')).toHaveFocus());
    expect(dialog.queryByRole('button', { name: CONFIRM })).toBeNull();
    expect(api.draft.status).not.toBe('SKIPPED');
  });

  it('a later month has a run: the mock refuses with LATER_RUN_EXISTS', async () => {
    const api = setup();
    await payrollApi.createRun(api.client, { legal_entity_id: api.draft.legal_entity_id, month: shiftMonth(api.draft.month, 1) });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText('لهذا الكيان النظامي مسير لشهر لاحق، فلا يمكن تخطّي هذا الشهر.')).toBeInTheDocument();
    expect(api.draft.status).toBe('DRAFT');
  });

  it.each([
    [[{ field: 'status', code: 'WAS_SENT' }], /أُرسل هذا المسير للموافقة من قبل/],
    [[{ field: 'status', code: 'RUN_NOT_OPEN' }], /لم يعد المسير مفتوحًا/],
    [[{ field: 'status', code: 'TRIAL_RUN' }], /هذا مسير تجريبي لمراجعة الأرقام فقط/],
  ])('409 %j: a plain sentence', async (details, sentence) => {
    const api = setup({ extra: [refusal('skip', details)] });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText(sentence)).toBeInTheDocument();
  });

  it('a skipped month shows its reason, and the skip is taken back with the note on moved installments', async () => {
    const api = setup();
    skipRun(api.payroll, api.draft, WHY);
    const { user } = await openPage(api);
    const skipped = within(await screen.findByRole('region', { name: PAGE }, { timeout: LATER }));
    expect(skipped.getByText(WHY)).toBeInTheDocument();

    await user.click(skipped.getByRole('button', { name: UNDO }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/تبقى أقساط السلف التي نقلها التخطّي في الشهر المضاف آخر السلفة/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: UNDO_CONFIRM }));
    expect(await screen.findByText('تم التراجع عن التخطّي. المسير مسودة من جديد: احسبه.')).toBeInTheDocument();
    expect(api.draft).toMatchObject({ status: 'DRAFT', skip_reason: null });
    expect(screen.queryByRole('region', { name: PAGE })).toBeNull();
  });

  it('taking the skip back is refused once a later month has a run, and needs payroll.run.manage', async () => {
    const api = setup();
    skipRun(api.payroll, api.draft, WHY);
    const reader = await openPage(api, api.draft.id, grantedPermissions(READ));
    await screen.findByRole('region', { name: PAGE }, { timeout: LATER });
    expect(screen.queryByRole('button', { name: UNDO })).toBeNull();
    reader.unmount();

    await payrollApi.createRun(api.client, { legal_entity_id: api.draft.legal_entity_id, month: shiftMonth(api.draft.month, 1) });
    const { user } = await openPage(api);
    await user.click(await screen.findByRole('button', { name: UNDO }, { timeout: LATER }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: UNDO_CONFIRM }));
    const alert = await dialog.findByRole('alert');
    expect(within(alert).getByText(/فلا يمكن التراجع عن تخطّي هذا الشهر/)).toBeInTheDocument();
    await waitFor(() => expect(alert.closest('[tabindex="-1"]')).toHaveFocus());
    expect(api.draft.status).toBe('SKIPPED');
  });

  it('the list of runs shows a skipped month with its reason', async () => {
    const api = setup();
    skipRun(api.payroll, api.draft, WHY);
    window.history.replaceState(null, '', PAYROLL_PATHS.monthRuns({ month: api.draft.month, view: 'list' }));
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const table = await screen.findByRole('table', { name: /^مجموعات الرواتب في / });
    const row = within(table).getAllByRole('row')[1]!;
    expect(within(row).getByText('متخطّى')).toBeInTheDocument();
    expect(within(row).getByText(WHY)).toBeInTheDocument();
  });
});

describe('a new run out of month order (T-0244 S5)', () => {
  const createRefused = (details: Array<{ field: string; code: string }>) =>
    http.post('*/v1/payroll/runs', () =>
      HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details } }, { status: 409 }),
    );

  async function create(api: ReturnType<typeof setup>) {
    window.history.replaceState(null, '', `/payroll/runs?new=${api.draft.month}`);
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR, locale: 'en' });
    const dialog = within(await screen.findByRole('dialog', { name: 'New payroll run' }));
    const entity = dialog.getByLabelText(/Legal entity/);
    await waitFor(() => expect(within(entity).getAllByRole('option').length).toBeGreaterThan(1));
    await user.selectOptions(entity, api.draft.legal_entity_id);
    await user.click(dialog.getByRole('button', { name: 'Create run' }));
    return dialog;
  }

  it('PREVIOUS_UNCLOSED names the month in the way and its status', async () => {
    const api = setup({
      extra: [createRefused([{ field: 'month', code: 'PREVIOUS_UNCLOSED' }, { field: 'previous_month:2026-10', code: 'CALCULATED' }])],
    });
    const dialog = await create(api);
    expect(await dialog.findByText(/is not locked yet \(status: Calculated\)\. Finish and lock it .* its month can be skipped from its page\./)).toBeInTheDocument();
  });

  it('PREVIOUS_UNCLOSED of a sent run does not offer the skip', async () => {
    const api = setup({
      extra: [createRefused([{ field: 'month', code: 'PREVIOUS_UNCLOSED' }, { field: 'previous_month:2026-10', code: 'APPROVED' }])],
    });
    const dialog = await create(api);
    expect(await dialog.findByText(/is not locked yet \(status: Approved\)\. Finish its approval and lock it before creating a later run\./)).toBeInTheDocument();
    expect(dialog.queryByText(/skipped/)).toBeNull();
  });

  it('without the month detail the sentence still reads', async () => {
    const api = setup({ extra: [createRefused([{ field: 'month', code: 'EARLIER_THAN_LATEST' }])] });
    const dialog = await create(api);
    expect(await dialog.findByText('This legal entity already has a run of a later month. A new run must be for a later month.')).toBeInTheDocument();
  });

  it('EARLIER_THAN_LATEST says a new run must be for a later month', async () => {
    const api = setup({ extra: [createRefused([{ field: 'month', code: 'EARLIER_THAN_LATEST' }, { field: 'latest_month:2026-12', code: 'DRAFT' }])] });
    const dialog = await create(api);
    expect(await dialog.findByText(/A new run must be for a later month\./)).toBeInTheDocument();
  });
});

describe('the skip safeguards (T-0244 S5, 0105)', () => {
  const PAID = 'أُقرّ بأن الأجر المستحق لكل واحد منهم عن هذا الشهر دُفع فعلًا خارج هذا النظام، وأعلم أن هذا النظام لن يدفعه.';

  function seed(api: ReturnType<typeof setup>) {
    const [first, second] = api.people.employees;
    const ref = (person: typeof first) => ({
      id: person!.id,
      employee_code: person!.employee_code,
      full_name_ar: person!.full_name_ar,
      full_name_en: person!.full_name_en,
    });
    seedSkipItems(api.payroll, api.draft.id, [
      { kind: 'PENALTY', item_id: '96000000-0000-4000-8000-000000000001', employee: ref(first), amount: 15_000, difference_ids: [] },
      {
        kind: 'ATTENDANCE_DIFFERENCE',
        item_id: '96000000-0000-4000-8000-000000000002',
        employee: ref(second),
        amount: -5_000,
        difference_ids: ['96000000-0000-4000-8000-000000000002'],
      },
      { kind: 'LOAN_INSTALLMENT', item_id: '96000000-0000-4000-8000-000000000003', employee: ref(first), amount: 50_000, difference_ids: [] },
    ]);
    return first!;
  }

  it('the dialog lists what goes back to waiting, by kind, and says each can be closed after the skip', async () => {
    const api = setup();
    seed(api);
    const { dialog } = await openDialog(api);
    const list = within(await dialog.findByRole('region', { name: 'ما يعود إلى الانتظار عند تخطّي الشهر' }, { timeout: LATER }));
    expect(list.getByText(/جزاء: بند واحد/)).toBeInTheDocument();
    expect(list.getByText(/إن صُرف أو خُصم خارج هذا النظام، فافتح الفروقات المفتوحة/)).toBeInTheDocument();
    expect(list.getByText(/إن خُصم قسط هذا الشهر خارج هذا النظام، فأغلقه هنا حتى لا يُخصم مرة ثانية/)).toBeInTheDocument();
    expect(list.getByText(/بعد التخطّي، وقبل إرسال المسير التالي/)).toBeInTheDocument();
    expect(list.queryByRole('button', { name: /^أغلق هذا البند/ })).toBeNull();
    // The next run takes the differences again (0105 counts a skipped month).
    expect(dialog.getByText(/وفروقات الحضور التي أخذها حساب هذا المسير تعود إلى الانتظار، ويأخذها المسير التالي/)).toBeInTheDocument();
  });

  it('wages due in the calculation: the count is said and the paid-outside confirmation is required', async () => {
    const api = setup();
    await payrollApi.calculate(api.client, api.draft.id);
    const due = (api.payroll.payslips.get(api.draft.id) ?? []).filter((slip) => slip.gross_amount > 0).length;
    expect(due).toBeGreaterThan(0);
    const { user, dialog } = await openDialog(api);
    expect(await dialog.findByText(/أجر مستحق في حساب هذا الشهر/, {}, { timeout: LATER })).toBeInTheDocument();
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('ضع علامة على هذا الإقرار أولًا.')).toBeInTheDocument();
    await waitFor(() => expect(dialog.getByRole('checkbox', { name: PAID })).toHaveFocus());
    expect(dialog.getByRole('checkbox', { name: PAID })).toHaveAccessibleDescription('ضع علامة على هذا الإقرار أولًا.');
    expect(skipMockOf(api.payroll).sent).toHaveLength(0);

    await user.click(dialog.getByRole('checkbox', { name: PAID }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(api.draft.status).toBe('SKIPPED'));
    expect(skipMockOf(api.payroll).sent).toEqual([{ reason: WHY, wages_paid_outside: true }]);
  });

  it('the server asks for the confirmation (calculated meanwhile): the count, then the same reason sent again', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    await dialog.findByRole('region', { name: 'ما يعود إلى الانتظار عند تخطّي الشهر' }, { timeout: LATER });
    expect(dialog.queryByRole('checkbox', { name: PAID })).toBeNull();
    await payrollApi.calculate(api.client, api.draft.id);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByRole('checkbox', { name: PAID })).not.toBeChecked();
    // Only the title is announced: the box is not inside a live region (u828w-12).
    expect(dialog.getAllByRole('alert').some((alert) => /أجر مستحق في حساب هذا الشهر/.test(alert.textContent ?? ''))).toBe(true);
    expect(dialog.getByRole('checkbox', { name: PAID }).closest('[role="alert"]')).toBeNull();
    expect(api.draft.status).toBe('CALCULATED');
    await user.click(dialog.getByRole('checkbox', { name: PAID }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(api.draft.status).toBe('SKIPPED'));
  });

  it('the skipped page lists what it gave back, and HR closes a penalty as settled outside', async () => {
    const api = setup();
    const first = seed(api);
    skipRun(api.payroll, api.draft, WHY);
    const { user } = await openPage(api);
    const list = within(await screen.findByRole('region', { name: 'ما أعاده التخطّي إلى الانتظار' }, { timeout: LATER }));
    expect(list.getByRole('link', { name: 'الفروقات المفتوحة لهذا الموظف' })).toBeInTheDocument();
    expect(list.getAllByRole('button', { name: /^أغلق هذا البند/ })).toHaveLength(2);

    await user.click(list.getByRole('button', { name: CLOSE_PENALTY }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'أغلق البند' }));
    expect(dialog.getByText('اختر كيف يُغلق البند.')).toBeInTheDocument();
    expect(dialog.getByText('الإغلاق نهائي: لا يمكن فتح البند بعده، ولا يعيده التراجع عن التخطّي.')).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: /^خُصم مبلغ هذا الشهر خارج هذا النظام/ }));
    await user.type(dialog.getByRole('textbox', { name: /السبب/ }), 'حُسم في النظام السابق');
    await user.click(dialog.getByRole('button', { name: 'أغلق البند' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(skipMockOf(api.payroll).closed).toEqual([{ outcome: 'SETTLED_OUTSIDE', reason: 'حُسم في النظام السابق' }]);
    expect(list.getByText('حُسم في النظام السابق')).toBeInTheDocument();
    expect(list.getByText('خُصم مبلغ هذا الشهر خارج هذا النظام. ما بقي منه، إن بقي، يخصمه المسير التالي.')).toBeInTheDocument();
    expect(list.queryByRole('button', { name: CLOSE_PENALTY })).toBeNull();
    expect(list.getByRole('button', { name: CLOSE_LOAN })).toBeInTheDocument();
    expect(first.id).toBeTruthy();
  });

  it('a moved loan installment is only settled outside: that month\'s installment, never waived', async () => {
    const api = setup();
    seed(api);
    skipRun(api.payroll, api.draft, WHY);
    const { user } = await openPage(api);
    const list = within(await screen.findByRole('region', { name: 'ما أعاده التخطّي إلى الانتظار' }, { timeout: LATER }));
    await user.click(list.getByRole('button', { name: CLOSE_LOAN }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getAllByRole('radio')).toHaveLength(1);
    expect(dialog.queryByRole('radio', { name: /^إسقاط كل ما بقي منه/ })).toBeNull();
    expect(dialog.getByText(/يُعدّ هذا القسط وحده مدفوعًا، لا باقي السلفة/)).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: /^خُصم قسط هذا الشهر خارج هذا النظام/ }));
    await user.type(dialog.getByRole('textbox', { name: /السبب/ }), 'خُصم القسط في النظام السابق');
    await user.click(dialog.getByRole('button', { name: 'أغلق البند' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(skipMockOf(api.payroll).closed).toEqual([{ outcome: 'SETTLED_OUTSIDE', reason: 'خُصم القسط في النظام السابق' }]);
    expect(list.getByText(/خُصم قسط هذا الشهر خارج هذا النظام، فلن يُخصم مرة أخرى/)).toBeInTheDocument();
    expect(list.queryByRole('button', { name: CLOSE_LOAN })).toBeNull();
  });

  it.each([
    [[{ field: 'item', code: 'IN_RUN' }, { field: 'run_month:2027-01', code: 'REVIEWED' }], /وقد أُرسل للموافقة، فلا يمكن إغلاقه الآن/],
    [[{ field: 'item', code: 'NOT_WAITING' }], /خصمه مسير بعد ذلك، أو أغلقه شخص آخر/],
    [[{ field: 'item', code: 'INSTALLMENT_DEDUCTED' }], /فقد خُصم مرتين: سجّل المبلغ سدادًا مبكرًا من صفحة السلفة/],
    [[{ field: 'item', code: 'INSTALLMENT_SETTLED' }], /سُجّل هذا القسط مدفوعًا من قبل، فلن يخصمه أي مسير/],
    [[{ field: 'item', code: 'INSTALLMENT_CHANGED' }], /سجّل المبلغ الذي خُصم سدادًا مبكرًا من صفحة السلفة/],
    [[{ field: 'item', code: 'LOAN_REPLANNED' }], /وُضعت للسلفة خطة أقساط جديدة بعد التخطّي/],
    [[{ field: 'item', code: 'LOAN_NOT_ACTIVE' }], /السلفة غير سارية/],
    [[{ field: 'item', code: 'SKIP_UNDONE' }], /تراجع أحد عن التخطّي الذي نقل هذا القسط/],
    [[{ field: 'item', code: 'OBJECTION_OPEN' }], /اعتراض الموظف عليه ما زال مفتوحًا/],
    [[{ field: 'outcome', code: 'CLOSED_ALREADY' }], /أُغلق هذا البند من قبل/],
    [[{ field: 'outcome', code: 'SETTLE_ONLY' }], /قسط السلفة يُعلَّم فقط بأنه خُصم خارج هذا النظام/],
    [[{ field: 'item', code: 'SKIP_LATER_RUN_HOLDS_INSTALLMENT' }], /قسطًا لاحقًا من هذه السلفة، فإغلاق هذا القسط الآن يجعل شهرًا واحدًا يخصم قسطين/],
  ])('closing refused %j: a sentence that takes the focus', async (details, sentence) => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/skip-items/:itemId/close', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details } }, { status: 409 }),
        ),
      ],
    });
    seed(api);
    skipRun(api.payroll, api.draft, WHY);
    const { user } = await openPage(api);
    await user.click(await screen.findByRole('button', { name: CLOSE_PENALTY }, { timeout: LATER }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('radio', { name: /^إسقاط كل ما بقي منه/ }));
    await user.type(dialog.getByRole('textbox', { name: /السبب/ }), 'تنازلت الشركة عن الجزاء');
    await user.click(dialog.getByRole('button', { name: 'أغلق البند' }));
    const alert = await dialog.findByRole('alert');
    expect(within(alert).getByText(sentence)).toBeInTheDocument();
    await waitFor(() => expect(alert.closest('[tabindex="-1"]')).toHaveFocus());
  });

  it('PAYROLL_BUSY keeps the form, to be sent again', async () => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/skip-items/:itemId/close', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details: [{ field: 'item', code: 'PAYROLL_BUSY' }] } }, { status: 409 }),
        ),
      ],
    });
    seed(api);
    skipRun(api.payroll, api.draft, WHY);
    const { user } = await openPage(api);
    await user.click(await screen.findByRole('button', { name: CLOSE_PENALTY }, { timeout: LATER }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('radio', { name: /^إسقاط كل ما بقي منه/ }));
    await user.type(dialog.getByRole('textbox', { name: /السبب/ }), 'تنازلت الشركة عن الجزاء');
    await user.click(dialog.getByRole('button', { name: 'أغلق البند' }));
    expect(await dialog.findByText(/أخذ مسيرٌ هذا البند أو تركه للتو، فلم يُغلق/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'أغلق البند' })).toBeInTheDocument();
  });

  it('the run after a skipped month says its wage is not added', async () => {
    const api = setup();
    api.draft.previous_month_skipped = api.locked.month;
    const { user } = await openPage(api);
    expect((await openNotes(user)).getByText(/متخطًّى: هذا المسير لا يضيف أجره\. لكنه يأخذ ما أعاده التخطّي/)).toBeInTheDocument();
  });
});
