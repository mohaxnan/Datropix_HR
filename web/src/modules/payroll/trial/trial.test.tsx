import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { approveRun, calculate, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { trialOf } from '@/mocks/payrollTrialHandlers';
import { defaultGroupOf } from '@/mocks/payGroupsMock';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from '../payrollApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { PayTab } from '../PayTab';
import type { PayrollRun } from '../payrollTypes';
import { summaryFileName } from './SummaryPdfButton';
import { lockedEntities, trialMonthOf, trialRefusalOf } from './trialModel';
import { closePanel, openNotes, openSummary, runAction, runActions } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const MANAGE = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead];
const HR = grantedPermissions(MANAGE);
const EXPORT = grantedPermissions([...MANAGE, PERMISSION.payrollRunExport, PERMISSION.payrollRunLock]);
/** The first entity has a locked run in the mock; the second has none. */
const [LIVE, FRESH] = MOCK_LEGAL_ENTITIES.map(({ id }) => id) as [string, string];
const TRIAL_BUTTON = 'إنشاء مسير تجريبي';
const PDF_BUTTON = /^(تحميل التقرير|ملخص المسير PDF)$/;

const conflict = (field: string, code: string, extra: Array<{ field: string; code: string }> = []): ApiFailure => ({
  kind: 'error',
  code: 'CONFLICT',
  requestId: null,
  details: [{ field, code }, ...extra],
});

function setup({ extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  const thisMonth = monthOf(payroll.today);
  return { client, payroll, thisMonth };
}

/** A trial run of the second entity, made the way the screen makes it. */
async function trialRun(api: ReturnType<typeof setup>, { month = api.thisMonth, calculated = true } = {}) {
  const created = await payrollApi.createTrialRun(api.client, { legal_entity_id: FRESH, month });
  const run = api.payroll.runs.find(({ id }) => id === created.data!.id)!;
  if (calculated) calculate(api.payroll, run);
  return run;
}

async function openRun(api: ReturnType<typeof setup>, run: PayrollRun, permissions = HR) {
  const view = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions });
  await screen.findByRole('heading', { level: 1 });
  return view;
}

let files: string[];
beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs');
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    files.push(this.download);
  });
});
afterEach(() => vi.restoreAllMocks());

describe('trial run rules on the screen (T-0244 S9)', () => {
  it('reads each refusal from its own field only', () => {
    expect(trialRefusalOf(conflict('status', 'TRIAL_RUN'))).toBe('TRIAL_RUN');
    expect(trialRefusalOf(conflict('legal_entity_id', 'LIVE_RUN_LOCKED'))).toBe('LIVE_RUN_LOCKED');
    expect(trialRefusalOf(conflict('run', 'TRIAL_RUN_EXISTS'))).toBe('TRIAL_RUN_EXISTS');
    expect(trialRefusalOf(conflict('month', 'TRIAL_RUN'))).toBeNull();
    expect(trialRefusalOf(conflict('status', 'RUN_NOT_OPEN'))).toBeNull();
    expect(trialRefusalOf({ ...conflict('status', 'TRIAL_RUN'), code: 'FORBIDDEN', kind: 'denied' })).toBeNull();
    expect(trialRefusalOf(null)).toBeNull();
  });

  it('finds the trial month of a refused lock, and nothing that is not a month', () => {
    expect(trialMonthOf(conflict('run', 'TRIAL_RUN_EXISTS', [{ field: 'trial_month:2026-11', code: 'CALCULATED' }]))).toBe('2026-11');
    expect(trialMonthOf(conflict('run', 'TRIAL_RUN_EXISTS', [{ field: 'trial_month:soon', code: 'DRAFT' }]))).toBeNull();
    expect(trialMonthOf(conflict('run', 'TRIAL_RUN_EXISTS'))).toBeNull();
  });

  it('an entity pays for real after a lock, also when that run was reopened since', () => {
    const runs = [
      { legal_entity_id: 'a', status: 'LOCKED' as const, reopen_count: 0 },
      { legal_entity_id: 'b', status: 'CALCULATED' as const, reopen_count: 1 },
      { legal_entity_id: 'c', status: 'APPROVED' as const, reopen_count: 0 },
    ];
    expect([...lockedEntities(runs, ['d'])].sort()).toEqual(['a', 'b', 'd']);
  });

  it('names the summary file by month, trial and language', () => {
    expect(summaryFileName({ month: '2026-05', is_trial: false }, 'AR')).toBe('payroll-summary-2026-05.pdf');
    expect(summaryFileName({ month: '2026-05', is_trial: true }, 'EN')).toBe('payroll-summary-2026-05-trial-en.pdf');
  });
});

/** The ⋮ of the entity that never ran a month. */
async function openMenu(user: ReturnType<typeof renderScreen>['user']) {
  await user.click(await screen.findByRole('button', { name: `إجراءات مجموعة ${MOCK_LEGAL_ENTITIES[1]!.name_ar}` }));
  await screen.findByRole('menu');
}

describe('creating a trial run (T-0244 S9)', () => {
  it('is offered for an entity without a locked run, explains the month slot, and the list marks it TRIAL', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await openMenu(user);
    await user.click(screen.getByRole('menuitem', { name: TRIAL_BUTTON }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/يأخذ مكان مسير شهره: احذفه قبل أن تنشئ المسير الحقيقي/)).toBeInTheDocument();
    expect(dialog.getByText(/لا يُرسل للموافقة ولا يُتخطى ولا يُقفل ولا يُصرف/)).toBeInTheDocument();
    // Of the group it was asked for: its legal entity is the only choice.
    const entity = dialog.getByRole('combobox', { name: /الكيان النظامي/ }) as HTMLSelectElement;
    expect([...entity.options].map(({ value }) => value)).toEqual(['', FRESH]);
    expect(entity.value).toBe(FRESH);

    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير التجريبي' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    const created = api.payroll.runs.find(({ is_trial }) => is_trial)!;
    expect(created).toMatchObject({ legal_entity_id: FRESH, month: api.thisMonth, status: 'DRAFT' });

    window.history.replaceState(null, '', '/payroll/runs');
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    expect(await screen.findAllByText('تجريبي')).toHaveLength(1);
  });

  it('is not offered when every entity has a locked run, nor without payroll.run.manage', async () => {
    const api = setup();
    api.payroll.runs.push({ ...api.payroll.runs[0]!, id: '90000000-0000-4000-8000-0000000fffff', legal_entity_id: FRESH, pay_group_id: defaultGroupOf(api.payroll, FRESH).id, month: '2020-01', status: 'LOCKED' });
    const first = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await openMenu(first.user);
    expect(screen.queryByRole('menuitem', { name: TRIAL_BUTTON })).toBeNull();
    first.unmount();

    api.payroll.runs.pop();
    const reader = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    await openMenu(reader.user);
    expect(screen.getAllByRole('menuitem')).toHaveLength(1);
  });

  it('the server is the truth: LIVE_RUN_LOCKED says why, and the button goes for that entity', async () => {
    const api = setup();
    // Locked in another tab after the list was read.
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await openMenu(user);
    api.payroll.runs.push({ ...api.payroll.runs[0]!, id: '90000000-0000-4000-8000-0000000eeeee', legal_entity_id: FRESH, status: 'LOCKED', month: '2020-01' });
    await user.click(screen.getByRole('menuitem', { name: TRIAL_BUTTON }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير التجريبي' }));
    expect(await dialog.findByText('المسير التجريبي متاح فقط قبل إقفال أول مسير لهذا الكيان النظامي، وقد أُقفل له مسير من قبل.')).toBeInTheDocument();
    expect(api.payroll.runs.some(({ is_trial }) => is_trial)).toBe(false);
    await user.click(dialog.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await openMenu(user);
    expect(screen.queryByRole('menuitem', { name: TRIAL_BUTTON })).toBeNull();
  });

  it('a month that has a run already: the trial run would take its place, so another month or delete it first', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await openMenu(user);
    // Made in another tab after the list was read.
    await payrollApi.createRun(api.client, { legal_entity_id: FRESH, month: api.thisMonth });
    await user.click(screen.getByRole('menuitem', { name: TRIAL_BUTTON }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير التجريبي' }));
    expect(await dialog.findByText(/والمسير التجريبي يأخذ مكان مسير الشهر\. اختر شهرًا آخر أو احذف ذلك المسير أولًا\./)).toBeInTheDocument();
  });
});

describe('a trial run on its page (T-0244 S9)', () => {
  it('shows TRIAL, what it never does, why send / skip / lock are not there, and can be deleted', async () => {
    const api = setup();
    const run = await trialRun(api);
    const { user } = await openRun(api, run, EXPORT);
    expect(screen.getByText('تجريبي')).toBeInTheDocument();
    const notes = await openNotes(user);
    expect(notes.getByText('هذا مسير تجريبي')).toBeInTheDocument();
    expect(notes.getByText(/يأخذ مكان مسير .*: احذفه قبل أن تنشئ المسير الحقيقي لهذا الشهر/)).toBeInTheDocument();
    expect(notes.getByText('لا يُرسل المسير التجريبي للموافقة ولا يُتخطى ولا يُقفل، لذلك لا تظهر أزرار الإرسال للموافقة والتخطي والإقفال.')).toBeInTheDocument();
    // No entry form on a trial run, and one line says why.
    expect(notes.getByText(/^لا تُدخل بنود في المسير التجريبي/)).toBeInTheDocument();
    await closePanel(user);
    // Only the stage a trial run can reach.
    expect(within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem')).toHaveLength(1);
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'أقفل المسير' })).toBeNull();
    expect((await runActions(user)).filter((name) => /الحساب|تخطّي|حذف/.test(name))).toEqual(['حذف المسير']);
    // To calculate again is all there is to do with it.
    expect(screen.getByRole('button', { name: 'أعد الحساب' })).toBeInTheDocument();

    await runAction(user, 'حذف المسير');
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/لم يُصرف منه شيء ولم يره الموظفون، ويصبح الشهر متاحًا للمسير الحقيقي\./)).toBeInTheDocument();
    await user.click(await dialog.findByRole('checkbox', { name: 'أفهم أن المسير يُحذف نهائيًا' }));
    await user.click(dialog.getByRole('button', { name: 'احذف المسير نهائيًا' }));
    await waitFor(() => expect(window.location.pathname).toBe('/payroll/runs'));
    expect(api.payroll.runs).not.toContain(run);
    // The month is free again for the real run.
    expect((await payrollApi.createRun(api.client, { legal_entity_id: FRESH, month: api.thisMonth })).response.status).toBe(201);
  });

  it('a live run of the entity is not locked while the trial run exists: the sentence names its month and the way there', async () => {
    const api = setup();
    const trial = await trialRun(api);
    const earlier = shiftMonth(api.thisMonth, -1);
    const live = (await payrollApi.createRun(api.client, { legal_entity_id: FRESH, month: earlier })).data!;
    const stored = api.payroll.runs.find(({ id }) => id === live.id)!;
    calculate(api.payroll, stored);
    sendRun(api.payroll, stored);
    approveRun(api.payroll, stored.id);
    const { user } = await openRun(api, stored, EXPORT);
    await user.click(screen.getByRole('button', { name: 'أقفل المسير' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'نعم، أقفل المسير' }));
    expect(await dialog.findByText('احذف المسير التجريبي لهذا الكيان النظامي أولًا، ثم أعد محاولة الإقفال.')).toBeInTheDocument();
    expect(dialog.getByText(/^المسير التجريبي هو مسير /)).toBeInTheDocument();
    expect(dialog.getByRole('link', { name: 'افتح مسيرات هذا الكيان النظامي' })).toHaveAttribute('href', `/payroll/runs?entity=${FRESH}&month=${trial.month}`);
    expect(dialog.queryByRole('button', { name: 'نعم، أقفل المسير' })).toBeNull();
    expect(stored.status).toBe('APPROVED');
    expect(trial.is_trial).toBe(true);
  });

  it('calculating a trial run after the entity locked a run says why and what to do', async () => {
    const api = setup();
    const draft = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    const run = { ...draft, id: '90000000-0000-4000-8000-0000000ddddd', legal_entity_id: LIVE, month: '2020-02', is_trial: true };
    api.payroll.runs.push(run);
    const { user } = await openRun(api, run);
    await user.click(screen.getByRole('button', { name: 'احسب المسير' }));
    expect(await screen.findByText(/^لم يعد هذا المسير التجريبي يُحسب، لأن مسيرًا لهذا الكيان النظامي أُقفل\. احذفه/)).toBeInTheDocument();
    expect(run.status).toBe('DRAFT');
  });

  it('sending refused as a trial run (another tab): the sentence, not a general error', async () => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/review', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details: [{ field: 'status', code: 'TRIAL_RUN' }] } }, { status: 409 }),
        ),
      ],
    });
    const run = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    calculate(api.payroll, run);
    const { user } = await openRun(api, run);
    await user.click(screen.getByRole('button', { name: 'إرسال المسير للموافقة' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'نعم، أرسل للموافقة' }));
    expect(await dialog.findByText('المسير التجريبي لا يُرسل للموافقة ولا يُتخطى. احذفه ثم أنشئ المسير الحقيقي لهذا الشهر.')).toBeInTheDocument();
  });

  it('the mock follows the server: a trial run is never sent or skipped', async () => {
    const api = setup();
    const run = await trialRun(api);
    const sent = await payrollApi.review(api.client, run.id);
    expect(sent.response.status).toBe(409);
    expect(JSON.stringify(sent.error)).toContain('TRIAL_RUN');
    const skipped = await api.client.POST('/v1/payroll/runs/{run_id}/skip', { params: { path: { run_id: run.id } }, body: { reason: 'لا رواتب هذا الشهر' } });
    expect(skipped.response.status).toBe(409);
    expect(run.status).toBe('CALCULATED');
    const entry = await payrollApi.addEntry(api.client, run.id, { employee_id: api.payroll.people.employees[3]!.id, kind: 'ADDITION', code: 'BONUS', amount: 10_000, note: 'x' });
    expect(entry.response.status).toBe(409);
    expect(api.payroll.entries).toHaveLength(0);
  });
});

describe('the run summary PDF (T-0244 S9)', () => {
  async function calculatedRun(api: ReturnType<typeof setup>) {
    const run = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    calculate(api.payroll, run);
    return run;
  }

  it('downloads in Arabic or English with payroll.run.export', async () => {
    const api = setup();
    const run = await calculatedRun(api);
    const { user } = await openRun(api, run, EXPORT);
    await openSummary(user);
    await user.click((await screen.findAllByRole('button', { name: PDF_BUTTON }))[0]!);
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['بالعربية', 'بالإنجليزية']);
    await user.click(screen.getByRole('menuitem', { name: 'بالعربية' }));
    await waitFor(() => expect(files).toEqual([`payroll-summary-${run.month}.pdf`]));
    await user.click(screen.getAllByRole('button', { name: PDF_BUTTON })[0]!);
    await user.click(await screen.findByRole('menuitem', { name: 'بالإنجليزية' }));
    await waitFor(() => expect(files).toEqual([`payroll-summary-${run.month}.pdf`, `payroll-summary-${run.month}-en.pdf`]));
    expect(trialOf(api.payroll).summaryPdfs).toEqual([
      { runId: run.id, language: 'AR' },
      { runId: run.id, language: 'EN' },
    ]);
  });

  it('a trial run has its own file name', async () => {
    const api = setup();
    const run = await trialRun(api);
    const { user } = await openRun(api, run, EXPORT);
    await openSummary(user);
    await user.click((await screen.findAllByRole('button', { name: PDF_BUTTON }))[0]!);
    await user.click(await screen.findByRole('menuitem', { name: 'بالعربية' }));
    await waitFor(() => expect(files).toEqual([`payroll-summary-${run.month}-trial.pdf`]));
  });

  it('is not offered without the right, nor before the run is calculated', async () => {
    const api = setup();
    const draft = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    const first = await openRun(api, draft, EXPORT);
    // Nothing calculated: there is no summary to open.
    expect(screen.queryByRole('button', { name: 'عرض ملخص المسير' })).toBeNull();
    first.unmount();
    calculate(api.payroll, draft);
    const second = await openRun(api, draft, HR);
    await openSummary(second.user);
    expect(screen.queryByRole('button', { name: PDF_BUTTON })).toBeNull();
  });

  it('a right taken away meanwhile names it; a run calculated nowhere says to calculate it', async () => {
    const api = setup();
    const run = await calculatedRun(api);
    trialOf(api.payroll).exportAllowed = false;
    const { user } = await openRun(api, run, EXPORT);
    await openSummary(user);
    await user.click((await screen.findAllByRole('button', { name: PDF_BUTTON }))[0]!);
    await user.click(await screen.findByRole('menuitem', { name: 'بالعربية' }));
    expect(await screen.findByText('لم يُنزَّل الملخص: لا تملك صلاحية «تصدير ملف التحويل البنكي». اطلبها من مالك الحساب.')).toBeInTheDocument();
    expect(files).toEqual([]);

    trialOf(api.payroll).exportAllowed = true;
    Object.assign(run, { status: 'DRAFT', calculated_at: null });
    await user.click(screen.getAllByRole('button', { name: PDF_BUTTON })[0]!);
    await user.click(await screen.findByRole('menuitem', { name: 'بالعربية' }));
    expect(await screen.findByText('احسب المسير أولًا: الملخص يُبنى من آخر حساب.')).toBeInTheDocument();
  });
});

describe('older screens do not take a trial run for a real one (T-0244 S9, ux B1)', () => {
  const en = (month: string) =>
    new Intl.DateTimeFormat('en-GB', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

  it('the employee pay tab marks the trial month, and the add dialog never offers the trial run', async () => {
    const api = setup();
    const previous = api.payroll.runs.find(({ status }) => status === 'LOCKED')!;
    const current = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    // A live open run last month, and this month's run is a trial run.
    Object.assign(previous, { status: 'CALCULATED', locked_at: null, approved_at: null, reviewed_at: null, approval_request_id: null });
    Object.assign(current, { is_trial: true });
    const person = api.payroll.people.employees[0]!;
    const employee = { id: person.id, legal_entity_id: person.legal_entity_id, name: person.full_name_en, code: person.employee_code };
    const { user } = renderScreen(<PayTab employee={employee} />, { client: api.client, permissions: HR, locale: 'en' });

    const card = await screen.findByRole('article', { name: new RegExp(en(current.month)) });
    expect(within(card).getByText('Trial')).toBeInTheDocument();
    expect(within(card).getByText('Trial run: this pay is only a trial and is never paid.')).toBeInTheDocument();

    await user.click(await screen.findByRole('button', { name: 'Add deduction' }));
    const dialog = await screen.findByRole('dialog', { name: `Add deduction · ${employee.name} ${employee.code}` });
    // The one live open run is the month, said as text; the trial month is not there at all.
    expect(await within(dialog).findByText(`${en(previous.month)} · Calculated`)).toBeInTheDocument();
    expect(within(dialog).queryByLabelText(/Salary month/, { selector: 'select' })).toBeNull();
    expect(within(dialog).queryByText(new RegExp(en(current.month)))).toBeNull();
  });

  it('a live run refused because a trial run holds its month says to delete the trial run first', async () => {
    const api = setup();
    await trialRun(api, { calculated: false });
    window.history.replaceState(null, '', PAYROLL_PATHS.newRun(FRESH, api.thisMonth));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('option', { name: MOCK_LEGAL_ENTITIES[1]!.name_ar });
    // The trial run is known once the runs are read.
    await screen.findAllByText('تجريبي');
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    expect(await dialog.findByText('يأخذ مسير تجريبي مكان هذا الشهر. احذفه أولًا، ثم أنشئ المسير الحقيقي.')).toBeInTheDocument();
  });
});
