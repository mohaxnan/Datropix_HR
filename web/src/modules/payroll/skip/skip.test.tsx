import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { skipRun } from '@/mocks/payrollSkipHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { payrollApi } from '../payrollApi';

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
  await user.click(await screen.findByRole('button', { name: BUTTON }));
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
    expect(screen.queryByRole('button', { name: BUTTON })).toBeNull();
    first.unmount();

    const second = await openPage(api, api.locked.id);
    expect(screen.queryByRole('button', { name: BUTTON })).toBeNull();
    second.unmount();

    await openPage(api);
    expect(await screen.findByRole('button', { name: BUTTON })).toBeInTheDocument();
  });

  it('says what happens and that the wage is not added later, asks for a reason, and the page shows the skipped month', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    expect(dialog.getByText(NOT_ADDED)).toBeInTheDocument();
    expect(dialog.getByText(/تتأخر شهرًا واحدًا أقساطُ السلف/)).toBeInTheDocument();
    expect(dialog.getByText(/ولو لموظف واحد/)).toBeInTheDocument();
    // Attendance differences of the skipped month are taken by no other run today (B1).
    expect(dialog.getByText(/فلا يأخذها أي مسير آخر/)).toBeInTheDocument();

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
    expect(screen.queryByRole('button', { name: BUTTON })).toBeNull();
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
    [[{ field: 'status', code: 'WAS_SENT' }], /أُرسل هذا المسير للاعتماد من قبل/],
    [[{ field: 'status', code: 'RUN_NOT_OPEN' }], /لم يعد المسير مفتوحًا/],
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
    expect(dialog.getByText(/أقساط السلف التي أخّرها التخطّي تبقى في مكانها/)).toBeInTheDocument();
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
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const table = await screen.findByRole('table', { name: 'مسيرات الرواتب' });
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
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New run' }));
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
