import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { setDetails } from '@/mocks/payrollDetailsMock';
import { syntheticIban } from '@/mocks/synthetic';
import { exportMock, peopleShares } from '@/mocks/payrollExportMock';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { openSummary, runAction, runActions } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const READ = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunExport]);
const BUTTON = 'ملف البنك (حماية الأجور)';
const MAKE = 'جهّز ملف البنك';
const LATER = 2_000;

/** `count` 4: the first legal entity has employees 0–2, all with an IBAN (employee 4 of a larger set has none). */
function setup({ extra = [] as RequestHandler[], count = 4 } = {}) {
  const people = createPeopleDb({ count });
  for (const employee of people.employees) employee.iban ??= syntheticIban();
  const payroll = createPayrollDb({ people });
  const locked = payroll.runs.find(({ status }) => status === 'LOCKED')!;
  const slips = payroll.payslips.get(locked.id)!;
  const bodies: string[] = [];
  const queries: string[] = [];
  const spy = [
    http.post('*/v1/payroll/runs/:runId/wps-file', async ({ request }) => {
      bodies.push(await request.clone().text());
      return undefined;
    }),
    http.get('*/v1/payroll/runs/:runId/mudad-check', ({ request }) => {
      queries.push(new URL(request.url).search);
      return undefined;
    }),
  ];
  const client = createMockApiClient([...spy, ...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, people, locked, slips, bodies, queries };
}

async function openDialog(api: ReturnType<typeof setup>, permissions = HR) {
  const view = renderScreen(<PayrollRunPage runId={api.locked.id} />, { client: api.client, permissions });
  await runAction(view.user, BUTTON);
  return { ...view, dialog: within(await screen.findByRole('dialog', {}, { timeout: LATER })) };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:wps'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
});

describe('the bank file (WPS) of a locked run (T-0244 S9a)', () => {
  it('is called the bank file, says what is done with it, and is never a Mudad file', async () => {
    const api = setup();
    const { dialog } = await openDialog(api);
    expect(dialog.getByRole('heading', { name: /^ملف البنك \(حماية الأجور\) لشهر / })).toBeInTheDocument();
    expect(dialog.getByText(/ارفع الملف الذي أعاده البنك في مُدد، لا هذا الملف/)).toBeInTheDocument();
    expect(screen.queryByText(/ملف مُدد/)).toBeNull();
  });

  it('sends the value date, wage type and language chosen, then says what the header lacks with the way to fix it', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    const tomorrow = addDays(todayCivilDate(), 1);
    const date = dialog.getByLabelText(/^تاريخ الصرف/);
    await user.clear(date);
    await user.type(date, tomorrow);
    await user.selectOptions(dialog.getByLabelText(/^ما يصرفه الملف/), 'SETTLEMENTS');
    expect(dialog.getByText(/عمود الأجر الأساسي صفر/)).toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText(/^لغة الأسماء/), 'EN');
    await user.click(dialog.getByRole('button', { name: MAKE }));

    expect(await dialog.findByText(/^نُزِّل ملف البنك \(حماية الأجور\): /)).toBeInTheDocument();
    expect(JSON.parse(api.bodies[0]!)).toEqual({ value_date: tomorrow, wage_type: 'SETTLEMENTS', language: 'EN' });
    expect(dialog.getByText('مرجع الملف:')).toBeInTheDocument();
    // The mock entity has its payroll bank only: three gaps, in file order, each with the place to record it.
    const gaps = [...document.querySelectorAll('[data-header-gap]')].map((node) => node.getAttribute('data-header-gap'));
    expect(gaps).toEqual(['BANK_ESTABLISHMENT_ID', 'ESTABLISHMENT_ACCOUNT', 'MHRSD_ESTABLISHMENT_NUMBER']);
    const establishment = document.querySelector('[data-header-gap="BANK_ESTABLISHMENT_ID"]') as HTMLElement;
    expect(within(establishment).getByRole('link', { name: 'سجّله في الكيانات النظامية' })).toHaveAttribute('href', '/admin/company?tab=entities');
    const account = document.querySelector('[data-header-gap="ESTABLISHMENT_ACCOUNT"]') as HTMLElement;
    expect(within(account).getByRole('link', { name: 'سجّله في الكيانات النظامية' })).toHaveAttribute('href', '/admin/company?tab=entities');
    expect(account).toHaveTextContent('آيبان حساب الرواتب للكيان النظامي');
    expect(dialog.getByText('الخطوة التالية')).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: MAKE })).toBeNull();
    expect(api.locked.wps_exported_at).not.toBeNull();
  });

  it('proposes the pay day of the run while it is not past (T-0280 S1d)', async () => {
    const api = setup();
    const inThree = addDays(todayCivilDate(), 3);
    Object.assign(api.locked, { pay_date: inThree });
    const first = await openDialog(api);
    expect(first.dialog.getByLabelText(/^تاريخ الصرف/)).toHaveValue(inThree);
    first.unmount();
    Object.assign(api.locked, { pay_date: addDays(todayCivilDate(), -1) });
    const second = await openDialog(api);
    expect(second.dialog.getByLabelText(/^تاريخ الصرف/)).toHaveValue(todayCivilDate());
  });

  it('names who is left out and why: cash, a card without number, no IBAN — each with the place to fix it', async () => {
    const api = setup();
    const [cash, card, noIban] = api.slips;
    setDetails(api.people, cash!.employee_id, { salary_destination: 'CASH' });
    setDetails(api.people, card!.employee_id, { salary_destination: 'PAYROLL_CARD' });
    api.people.employees.find((one) => one.id === noIban!.employee_id)!.iban = null;
    exportMock(api.payroll).headers.set(api.locked.legal_entity_id, {
      payroll_bank_sarie_id: 'RJHI',
      bank_establishment_id: 'E1',
      mhrsd_establishment_no: '1-2',
      payroll_iban_last4: '7519',
    });
    const { user, dialog } = await openDialog(api);
    await user.click(dialog.getByRole('button', { name: MAKE }));

    expect(await dialog.findByText('لم يدخل الملف 3 موظفين:')).toBeInTheDocument();
    const reasons = [...document.querySelectorAll('[data-skip-reason]')].map((node) => node.getAttribute('data-skip-reason'));
    expect(reasons).toEqual(['CASH', 'MISSING_ACCOUNT', 'NO_IBAN']);
    const line = (reason: string) => document.querySelector(`[data-skip-reason="${reason}"]`) as HTMLElement;
    expect(line('CASH')).toHaveTextContent('يُصرف راتبه نقدًا لا عن طريق البنك (1)');
    expect(line('MISSING_ACCOUNT')).toHaveTextContent('لا رقم مسجّل لبطاقة الراتب أو للحساب في الخارج (1)');
    expect(within(line('NO_IBAN')).getByRole('link')).toHaveAttribute('href', `/people/employees/${noIban!.employee_id}/edit?field=iban`);
    expect(within(line('CASH')).getByRole('link')).toHaveAttribute('href', `/people/employees/${cash!.employee_id}?tab=pay`);
    // The header is complete, the payroll IBAN included: no gap.
    expect(document.querySelector('[data-header-gap]')).toBeNull();
  });

  it('refuses a payment date in the past before sending, and shows the server refusal under the field', async () => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/wps-file', () =>
          HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'value_date', code: 'IN_THE_PAST' }] } }, { status: 400 }),
        ),
      ],
    });
    const { user, dialog } = await openDialog(api);
    const date = dialog.getByLabelText(/^تاريخ الصرف/);
    await user.clear(date);
    await user.type(date, addDays(todayCivilDate(), -1));
    await user.click(dialog.getByRole('button', { name: MAKE }));
    expect(date).toHaveAccessibleDescription(/لا يكون تاريخ الصرف في الماضي/);
    expect(api.bodies).toHaveLength(0);

    // The server's own day may differ (midnight): its refusal lands under the same field.
    await user.clear(date);
    await user.type(date, todayCivilDate());
    await user.click(dialog.getByRole('button', { name: MAKE }));
    await waitFor(() => expect(date).toHaveAccessibleDescription(/لا يكون تاريخ الصرف في الماضي/));
    expect(api.bodies).toHaveLength(1);
  });

  it('is offered only on a locked run, and only with payroll.run.export', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunPage runId={api.locked.id} />, { client: api.client, permissions: grantedPermissions(READ) });
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(await runActions(user)).not.toContain(BUTTON);
  });
});

describe('the Mudad pre-check (T-0244 S9a)', () => {
  async function openCheck(api: ReturnType<typeof setup>, permissions = HR) {
    const view = renderScreen(<PayrollRunPage runId={api.locked.id} />, { client: api.client, permissions });
    await runAction(view.user, 'فحص المسير قبل مُدد');
    return view;
  }

  it('groups the findings by level, hardest first, each with its sentence and the place to fix it', async () => {
    const api = setup({ count: 8 });
    expect(api.slips.length).toBeGreaterThanOrEqual(4);
    const [cash, above, below] = api.slips;
    setDetails(api.people, cash!.employee_id, { salary_destination: 'CASH' });
    const basic = (slip: typeof above) => slip!.lines.find((line) => line.kind === 'EARNING' && line.code === 'BASIC')!.amount;
    // GOSI basic far below his basic: above the band (#818 compares with the GOSI basic). The other's whole GOSI wage far
    // above his basic: below half.
    const low = Math.floor(basic(above) / 2);
    setDetails(api.people, above!.employee_id, { gosi_registered_basic: low, gosi_registered_housing: 0, gosi_registered_wage: low, gosi_registered_wage_on: '2026-01-01' });
    setDetails(api.people, below!.employee_id, {
      gosi_registered_basic: basic(below),
      gosi_registered_housing: basic(below) * 2,
      gosi_registered_wage: basic(below) * 3,
      gosi_registered_wage_on: '2026-01-01',
    });
    await openCheck(api);

    expect(await screen.findByText(`الموظفون الذين يصرف لهم ملف البنك: ${api.slips.length - 1}`)).toBeInTheDocument();
    const levels = [...document.querySelectorAll('[data-mudad-level]')].map((node) => node.getAttribute('data-mudad-level'));
    expect(levels).toEqual(['ERROR', 'VIOLATION', 'UNCHECKED']);
    const level = (name: string) => within(document.querySelector(`[data-mudad-level="${name}"]`) as HTMLElement);

    const error = level('ERROR');
    expect(error.getByRole('heading', { name: 'سطور سيرفضها مُدد — عدد الموظفين: 1' })).toBeInTheDocument();
    expect(error.getByText(/والشركة لم تسجّل إعفاءً من الصرف عن طريق البنك/)).toBeInTheDocument();
    expect(error.getByRole('link', { name: 'سجّل إعفاء الصرف النقدي' })).toHaveAttribute('href', '/admin/settings/payroll?focus=payroll.cash_exemption_reference');
    expect(error.getByRole('link', { name: 'غيّر جهة صرف راتبه' })).toHaveAttribute('href', `/people/employees/${cash!.employee_id}?tab=pay`);

    const violation = level('VIOLATION');
    // The cash person is "not paid" for Mudad; the two GOSI bands are violations too.
    expect(violation.getByText(/^ليس في ملف البنك \(يُصرف راتبه نقدًا لا عن طريق البنك\)/)).toBeInTheDocument();
    const aboveRow = document.querySelector(`[data-mudad-code="BASIC_ABOVE_GOSI_WAGE"]`) as HTMLElement;
    expect(aboveRow).toHaveTextContent(`الأجر الأساسي: ${formatSar(basic(above))}`);
    expect(within(aboveRow).getByRole('link', { name: 'سجّل أجر التأمينات' })).toHaveAttribute('href', `/people/employees/${above!.employee_id}?tab=pay`);
    expect(document.querySelector(`[data-mudad-code="BASIC_BELOW_HALF_GOSI_WAGE"]`)).toHaveTextContent(`أدنى مبلغ بلا ملاحظة: ${formatSar(Math.floor((basic(below) * 3) / 2))}`);

    // Nobody else has a registered wage: not checked, never a guess (the cash person is not in the file at all).
    expect(level('UNCHECKED').getAllByText(/الأجر الأساسي المسجل في التأمينات غير مسجّل هنا/)).toHaveLength(api.slips.length - 3);
  });

  it('checks the other kind of file on request, and says when there is nothing to say', async () => {
    const api = setup();
    for (const slip of api.slips) {
      setDetails(api.people, slip.employee_id, { gosi_registered_basic: 1, gosi_registered_housing: 0, gosi_registered_wage: 1, gosi_registered_wage_on: '2026-01-01' });
    }
    const { user } = await openCheck(api);
    expect(await screen.findByText(/^الموظفون الذين يصرف لهم ملف البنك/)).toBeInTheDocument();
    expect(screen.getByLabelText(/^ما يصرفه الملف/)).toHaveAccessibleDescription('اختر ما ستختاره في ملف البنك: الفحص يتغيّر به.');
    await user.selectOptions(screen.getByLabelText(/^ما يصرفه الملف/), 'SETTLEMENTS');
    // Settlements carry no basic pay: neither GOSI band applies.
    expect(await screen.findByText('لا ملاحظات في الفحوص التي يقدر عليها النظام. قد يُظهر مُدد ملاحظات أخرى بعد أن يطابق ملف البنك مع التأمينات.')).toBeInTheDocument();
    expect(api.queries).toEqual(['?wage_type=WAGES', '?wage_type=SETTLEMENTS']);
  });

  it('says the reader may not read it (403) instead of failing', async () => {
    const api = setup({
      extra: [
        http.get('*/v1/payroll/runs/:runId/mudad-check', () =>
          HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }),
        ),
      ],
    });
    await openCheck(api);
    expect(await screen.findByText('ليست لديك صلاحية قراءة فحص هذا المسير.')).toBeInTheDocument();
  });

  it('is not shown without payroll.run.read', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunPage runId={api.locked.id} />, { client: api.client, permissions: grantedPermissions([PERMISSION.employeeRead]) });
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(await runActions(user)).not.toContain('فحص المسير قبل مُدد');
  });
});

describe('the run summary by salary destination and employment kind (T-0244 S8)', () => {
  it('shows every destination and both kinds the server sends, with people and net', async () => {
    const people = createPeopleDb({ count: 4 });
    const payroll = createPayrollDb({ people });
    const run = payroll.runs.find(({ status }) => status === 'DRAFT')!;
    calculate(payroll, run);
    const slips = payroll.payslips.get(run.id)!;
    setDetails(people, slips[0]!.employee_id, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '12345678901234567890' });
    setDetails(people, slips[1]!.employee_id, { salary_destination: 'FOREIGN_BANK_ACCOUNT' });
    const shares = peopleShares(payroll, run, slips);
    const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await openSummary(user);

    const destinations = within(await screen.findByRole('region', { name: 'جهات صرف الرواتب' }));
    // The heads, five destinations and the total of the run.
    expect(destinations.getAllByRole('row')).toHaveLength(7);
    const card = shares.by_salary_destination.find((row) => row.destination === 'PAYROLL_CARD')!;
    expect(destinations.getByRole('row', { name: /^بطاقة راتب/ })).toHaveTextContent(`1${formatSar(card.net)}`);
    // A foreign account without its number is read as missing.
    expect(destinations.getByRole('row', { name: /^لا رقم حساب مسجّل/ })).toHaveTextContent(/^لا رقم حساب مسجّل1/);
    expect(destinations.getByRole('row', { name: /^حساب بنكي في الخارج/ })).toHaveTextContent(/^حساب بنكي في الخارج0/);

    const kinds = within(screen.getByRole('region', { name: 'نوع التوظيف' }));
    expect(kinds.getByRole('row', { name: /^دوام كامل/ })).toHaveTextContent(`دوام كامل${slips.length}`);
    expect(kinds.getByRole('row', { name: /^دوام جزئي/ })).toHaveTextContent(/^دوام جزئي0/);
  });
});
