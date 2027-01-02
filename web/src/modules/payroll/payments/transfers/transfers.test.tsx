import { act, screen, waitFor, within } from '@testing-library/react';
import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { COLLEAGUE, employeeAnswers, paidByColleague, trackRun } from '@/mocks/paymentsMock';
import { setDetails } from '@/mocks/payrollDetailsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { preparedByColleague, transferPaidByColleague, transfersOf } from '@/mocks/transfersMock';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { formatSar } from '../../payrollModel';
import { PayrollRoutePage } from '../../PayrollRoutePage';
import { TransfersRoutePage } from './TransfersPage';

vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunExport, PERMISSION.settingsRead]);
const WHY = 'حُوّلت الرواتب من موقع البنك';
type Input = Schemas['PayrollTransferInput'];

/** Last month is locked. The reader is the first of its people; 1, 2 and 3 are in the wage file, 4 and 5 are paid directly, the last in cash. */
function setup(extra: (api: { db: ReturnType<typeof createPayrollDb> }) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 12 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.status === 'LOCKED')!;
  trackRun(db, run);
  const slips = db.payslips.get(run.id)!;
  slips.forEach(({ employee_id: id }, index) => {
    Object.assign(people.employees.find((one) => one.id === id)!, { iban: 'SA0000000000000000000000' });
    setDetails(people, id, { gosi_registered: index !== 4 && index !== 5 });
  });
  const last = slips.at(-1)!;
  setDetails(people, last.employee_id, { salary_destination: 'CASH' });
  const nameOf = (index: number) => people.employees.find((one) => one.id === slips.at(index)!.employee_id)!.full_name_ar;
  const sent: Input[] = [];
  const spy = http.post('*/v1/payroll/runs/:runId/transfers', async ({ request }) => {
    sent.push((await request.clone().json()) as Input);
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra({ db }), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const open = (path = PAYROLL_PATHS.payments(run.id), permissions = HR) => {
    window.history.replaceState(null, '', path);
    return renderScreen(path.startsWith(PAYROLL_PATHS.transfers()) ? <TransfersRoutePage /> : <PayrollRoutePage />, { client, permissions });
  };
  return { db, people, run, slips, nameOf, client, open, sent };
}
const block = async (name: string) => within(await screen.findByRole('region', { name }, { timeout: 10_000 }));
const dialog = () => within(screen.getByRole('dialog'));
const sum = (slips: ReadonlyArray<{ net_amount: number }>) => formatSar(slips.reduce((total, slip) => total + slip.net_amount, 0));

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}
beforeEach(() => setWidth(true));
afterEach(() => vi.restoreAllMocks());

describe('the blocks of a run', () => {
  it('one for each way with its people and its sum; the whole of one is marked as paid at once', async () => {
    const api = setup();
    const { user } = api.open();
    const direct = await block('تحويل مباشر');
    expect(direct.getByText('لم يُصرف')).toBeInTheDocument();
    expect(direct.getByText(sum(api.slips.slice(4, 6)), { exact: false })).toBeInTheDocument();
    await user.click(direct.getByRole('button', { name: 'تسجيل الصرف' }));
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(api.sent).toHaveLength(0);
    await user.type(dialog().getByLabelText(/^السبب/), WHY);
    await user.type(dialog().getByLabelText(/^رقم العملية/), 'TRX-7');
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await screen.findByText(/^سُجّل صرف الدفعة رقم 1\. العدد: 2\./)).toBeInTheDocument();
    expect(api.sent).toEqual([expect.objectContaining({ way: 'DIRECT', payslips: api.slips.slice(4, 6).map(({ id }) => ({ payslip_id: id, expected_version: 0 })), paid: { paid_on: expect.any(String), reason: WHY, reference: 'TRX-7' } })]);
    const paid = await block('تحويل مباشر');
    expect(paid.getByText('صُرف')).toBeInTheDocument();
    expect(paid.queryByRole('img')).toBeNull();
    expect(paid.getByRole('link', { name: 'متابعة الدفعات' })).toHaveAttribute('href', `/payroll/transfers?run=${api.run.id}&way=DIRECT`);
  });

  it('partly paid: who is left, how much, and the ring; the reader himself is never taken', async () => {
    const api = setup();
    paidByColleague(api.db, api.run, api.slips[1]!);
    const { user } = api.open();
    const wage = await block('ملف الأجور');
    expect(wage.getByText('صُرف لبعضهم')).toBeInTheDocument();
    expect(wage.getByRole('img', { name: /^صُرف لـ \d+% من الموظفين$/ })).toBeInTheDocument();
    const left = api.slips.filter((_, index) => index !== 1 && index !== 4 && index !== 5 && index !== api.slips.length - 1);
    expect(wage.getByText('المبلغ المتبقي').nextElementSibling).toHaveTextContent(sum(left));
    await user.click(wage.getByRole('button', { name: `تسجيل صرف الباقين (${left.length - 1})` }));
    expect(dialog().getByText(sum(left.slice(1)), { exact: false })).toBeInTheDocument();
  });

  it('cash without the exemption: no button, why, and the way to the settings', async () => {
    const api = setup();
    api.db.cashExempt = false;
    api.open();
    const cash = await block('نقدًا');
    expect(cash.getByText(/دون إعفاء مسجّل/)).toBeInTheDocument();
    expect(cash.getByRole('link')).toHaveAttribute('href', expect.stringContaining('/settings'));
    expect(cash.queryByRole('button', { name: /تسجيل/ })).toBeNull();
  });

  it('names who has no account, with the way to his file, and who says that nothing arrived', async () => {
    const api = setup();
    Object.assign(api.people.employees.find((one) => one.id === api.slips[2]!.employee_id)!, { iban: null });
    paidByColleague(api.db, api.run, api.slips[1]!);
    employeeAnswers(api.db, api.run, api.slips[1]!, 'NOT_RECEIVED', 'لم يصل');
    api.open();
    const missing = await block('بيانات ناقصة قبل الصرف');
    // No key without its words: the page reads two files of strings.
    expect(document.body).not.toHaveTextContent(/(payments|transfers)\.[a-zA-Z]/);
    expect(missing.getByRole('link', { name: api.nameOf(2) })).toHaveAttribute('href', expect.stringContaining(api.slips[2]!.employee_id));
    expect((await block('بلا حساب مكتمل')).queryByRole('button', { name: /تسجيل/ })).toBeNull();
    expect(screen.getByRole('link', { name: 'راجعهم الآن' })).toHaveAttribute('href', PAYROLL_PATHS.payments(api.run.id, 'denied'));
  });

  it('a reader sees the same sums and no button', async () => {
    const api = setup(({ db }) => [
      http.get('*/v1/payroll/runs/:runId/payment-blocks', async ({ params }) => {
        const full = await createMockApiClient(createPayrollHandlers(db)).GET('/v1/payroll/runs/{run_id}/payment-blocks', { params: { path: { run_id: String(params.runId) } } });
        return HttpResponse.json({ ...full.data!, blocks: full.data!.blocks.map((one) => ({ ...one, may_transfer: false, transfers: [] })) });
      }),
    ]);
    api.open(undefined, grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]));
    const direct = await block('تحويل مباشر');
    expect(direct.queryByRole('button')).toBeNull();
    expect(direct.getByText(sum(api.slips.slice(4, 6)), { exact: false })).toBeInTheDocument();
  });

  it('the Excel of one block is saved under the name of its month and way; a refusal is said', async () => {
    Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    let fail = false;
    const api = setup(() => [
      http.get('*/v1/payroll/runs/:runId/payment-blocks/export', () => (fail ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-9', details: [] } }, { status: 500 }) : undefined)),
    ]);
    const { user } = api.open();
    const excel = async () => {
      await user.click((await block('تحويل مباشر')).getByRole('button', { name: 'خيارات: تحويل مباشر' }));
      await user.click(await screen.findByRole('menuitem', { name: 'ملف Excel' }));
    };
    await excel();
    expect(await screen.findByText('حُفظ ملف Excel: تحويل مباشر.')).toBeInTheDocument();
    expect((click.mock.contexts[0] as HTMLAnchorElement).download).toBe(`salaries-${api.run.month}-direct.xlsx`);
    fail = true;
    await excel();
    expect(await screen.findByText('لم يُحفظ ملف Excel.')).toBeInTheDocument();
    expect(screen.queryByText('حُفظ ملف Excel: تحويل مباشر.')).toBeNull();
  });
});

describe('a transfer for chosen people', () => {
  it('is prepared, holds them, is marked as paid, and is cancelled again', async () => {
    const api = setup();
    const { user } = api.open(PAYROLL_PATHS.choosePeople(api.run.id, 'WAGE_FILE'));
    await user.click(await screen.findByRole('checkbox', { name: `اختر ${api.nameOf(1)}` }));
    await user.click(screen.getByRole('checkbox', { name: `اختر ${api.nameOf(2)}` }));
    expect(screen.queryByRole('checkbox', { name: `اختر ${api.nameOf(0)}` })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'تجهيز دفعة للصرف لاحقًا' }));
    await user.click(dialog().getByRole('button', { name: 'تجهيز الدفعة' }));
    expect(await screen.findByText(/^جُهّزت الدفعة رقم 1\. العدد: 2\./)).toBeInTheDocument();
    expect(window.location.search).toBe('');
    const list = within((await block('ملف الأجور')).getByRole('list', { name: 'دفعات بانتظار الصرف' }));

    await user.click(list.getByRole('button', { name: /^تسجيل الصرف/ }));
    await user.type(dialog().getByLabelText(/^السبب/), WHY);
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await screen.findByText(/^سُجّل صرف الدفعة رقم 1\./)).toBeInTheDocument();

    await user.click((await block('ملف الأجور')).getByRole('button', { name: 'خيارات: ملف الأجور' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء دفعة' }));
    expect(dialog().getByText(/هذا لا يعيد مالًا دُفع فعلًا/)).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), 'رُدّت من البنك كاملة');
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    expect(await screen.findByText('أُلغيت الدفعة رقم 1.')).toBeInTheDocument();
    expect((await block('ملف الأجور')).getByText('لم يُصرف')).toBeInTheDocument();
  });

  it('somebody else was first: names him, saves nothing, and goes on with the others', async () => {
    const api = setup();
    const { user } = api.open();
    await user.click((await block('تحويل مباشر')).getByRole('button', { name: 'تسجيل الصرف' }));
    preparedByColleague(api.db, api.run, [api.slips[4]!], COLLEAGUE);
    await user.type(dialog().getByLabelText(/^السبب/), WHY);
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await dialog().findByText(`راتب ${api.nameOf(4)} في دفعة أخرى.`)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await screen.findByText(/^سُجّل صرف الدفعة رقم 2\. العدد: 1\./)).toBeInTheDocument();
  });

  it('a lost answer: the second press sends the same key, and one transfer is made', async () => {
    let lost = true;
    const api = setup(({ db }) => [
      http.post('*/v1/payroll/runs/:runId/transfers', async ({ params, request }) => {
        if (!lost) return undefined;
        lost = false;
        await createMockApiClient(createPayrollHandlers(db)).POST('/v1/payroll/runs/{run_id}/transfers', { params: { path: { run_id: String(params.runId) } }, body: (await request.clone().json()) as Input });
        return HttpResponse.error();
      }),
    ]);
    const { user } = api.open();
    await user.click((await block('تحويل مباشر')).getByRole('button', { name: 'تسجيل الصرف' }));
    await user.type(dialog().getByLabelText(/^السبب/), WHY);
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    await waitFor(() => expect(dialog().getAllByRole('alert').length).toBeGreaterThan(0));
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await screen.findByText(/^سُجّل صرف الدفعة رقم 1\./)).toBeInTheDocument();
    expect(api.sent.map(({ idempotency_key: key }) => key)).toEqual([api.sent[0]!.idempotency_key, api.sent[0]!.idempotency_key]);
    expect(transfersOf(api.db)).toHaveLength(1);
  });

  it('who confirmed the receipt keeps his transfer from being cancelled, by name', async () => {
    const api = setup();
    const transfer = transferPaidByColleague(api.db, api.run, api.slips.slice(4, 6), COLLEAGUE, { paid_on: `${api.run.month}-28`, reason: WHY, reference: null });
    employeeAnswers(api.db, api.run, api.slips[5]!, 'RECEIVED');
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'خيارات الدفعة رقم 1' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدفعة' }));
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), 'رُدّت من البنك كاملة');
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    expect(await dialog().findByText(`أكّد ${api.nameOf(5)} استلام راتبه، فلا تُلغى الدفعة.`)).toBeInTheDocument();
    expect(transfer.state).toBe('PAID');
  });
});

describe('what has to be known before paying', () => {
  /** An open correction against person `index`, as HR makes it. */
  async function correct(api: ReturnType<typeof setup>, index: number) {
    const draft = { start_from: 'PAID' as const, keep: [], lines: [{ code: 'WORK_DAYS_DEDUCTED', days: 1 }] };
    const preview = await payrollApi.previewCorrection(api.client, api.run.id, api.slips[index]!.employee_id, draft);
    await payrollApi.createCorrection(api.client, api.run.id, api.slips[index]!.employee_id, { draft, check: preview.data!.check, reason: 'يوم غياب لم يُخصم', consent_on: api.db.today });
    return formatSar(-preview.data!.figures.net_difference);
  }

  it('an open correction against somebody stands on his block and in the form, also when he has left (q1162-1)', async () => {
    const api = setup();
    const owed = await correct(api, 4);
    api.people.employees.find(({ id }) => id === api.slips[4]!.employee_id)!.status = 'INACTIVE';
    const { user } = api.open();
    const direct = await block('تحويل مباشر');
    const line = (await direct.findByRole('link', { name: api.nameOf(4) })).closest('li')!;
    expect(line).toHaveTextContent(owed);
    expect(line).toHaveTextContent('انتهت خدمته، فلن يخصمه مسير قادم');
    expect((await block('ملف الأجور')).queryByText(/من تصحيح قسيمة/)).toBeNull();
    await user.click(direct.getByRole('button', { name: 'تسجيل الصرف' }));
    expect((await dialog().findByText(new RegExp(api.nameOf(4)))).closest('li')).toHaveTextContent(owed);
    expect(dialog().queryByRole('link')).toBeNull();
  });

  it('his own salary is named before he saves, and is not in the sum (q1162-3)', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(0, 2), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'تسجيل الصرف' }));
    expect(await dialog().findByText(/^راتبك أنت في هذه الدفعة/)).toHaveTextContent(formatSar(api.slips[0]!.net_amount));
    expect(dialog().getByText(/^موظف واحد/)).toHaveTextContent(formatSar(api.slips[1]!.net_amount));
  });

  it('says no sum and saves nothing before it is known who is in it (q1162-6)', async () => {
    let go = () => {};
    const held = new Promise<void>((resolve) => (go = resolve));
    const api = setup(() => [http.get('*/v1/payroll/runs/:runId/payment-blocks', () => held.then(() => undefined))]);
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(0, 2), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'تسجيل الصرف' }));
    expect(dialog().getByRole('button', { name: 'تسجيل الصرف' })).toBeDisabled();
    expect(dialog().queryByText(/^موظفان/)).toBeNull();
    go();
    expect(await dialog().findByText(/^موظف واحد/)).toBeInTheDocument();
    expect(dialog().getByRole('button', { name: 'تسجيل الصرف' })).toBeEnabled();
  });

  it('changed by somebody else meanwhile: the second save goes with the transfer as it is now (q1162-2)', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'تسجيل الصرف' }));
    await user.type(dialog().getByLabelText(/^السبب/), WHY);
    transfer.version += 1;
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await dialog().findByText(/^تغيّرت هذه الدفعة بعد أن فتحتها/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'تسجيل الصرف' }));
    expect(await screen.findByText(/^سُجّل صرف الدفعة رقم 1\./)).toBeInTheDocument();
  });
});

describe('the bank file of a transfer', () => {
  beforeEach(() => void Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() }));
  const withoutIban = (api: ReturnType<typeof setup>, index: number) => Object.assign(api.people.employees.find(({ id }) => id === api.slips[index]!.employee_id)!, { iban: null });

  it('whom it leaves out leaves the transfer and is to be paid again', async () => {
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    withoutIban(api, 2);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    await user.click(await dialog().findByRole('button', { name: 'جهّز ملف البنك' }));
    expect(await dialog().findByText(/^من لم يدخل الملف خرج من الدفعة/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(await screen.findByText('لم يدخل ملف البنك، وراتبه لم يُصرف')).toBeInTheDocument();
    expect(transfer.slips.map(({ gone }) => gone)).toEqual([null, 'NOT_IN_FILE']);
  });

  it('nobody can be in it: each with his reason, and the transfer stays', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 2), COLLEAGUE);
    withoutIban(api, 1);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    await user.click(await dialog().findByRole('button', { name: 'جهّز ملف البنك' }));
    expect(await dialog().findByText(/^لم يُعدّ الملف/)).toBeInTheDocument();
    expect(dialog().getByText(/لا يوجد رقم آيبان/)).toBeInTheDocument();
    expect(transfer.file_exported_at).toBeNull();
  });

  it('made before, it is not made again without somebody: who, why, and what to do', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    Object.assign(transfer, { file_exported_at: '2026-12-29T08:00:00Z', file_value_date: '2026-12-30', file_wage_type: 'WAGES' });
    withoutIban(api, 2);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    await user.click(await dialog().findByRole('button', { name: 'جهّز ملف البنك' }));
    expect(await dialog().findByText(/^أُعدّ ملف البنك لهذه الدفعة من قبل/)).toBeInTheDocument();
    expect(dialog().getByText(`${api.nameOf(2)}: لا يوجد رقم آيبان`)).toBeInTheDocument();
    expect(transfer.slips.map(({ gone }) => gone)).toEqual([null, null]);
  });

  it('made before, it is the same file again; another day is confirmed first', async () => {
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const files: Array<Schemas['WpsFileInput']> = [];
    const api = setup(() => [
      http.post('*/v1/payroll/runs/:runId/wps-file', async ({ request }) => {
        files.push((await request.clone().json()) as Schemas['WpsFileInput']);
        return undefined;
      }),
    ]);
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    // Its day is over: as the same file it goes all the same.
    Object.assign(transfer, { file_exported_at: '2026-12-29T08:00:00Z', file_value_date: '2026-12-30', file_wage_type: 'SETTLEMENTS' });
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    const make = async () => user.click(await dialog().findByRole('button', { name: 'جهّز ملف البنك' }));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    expect(await dialog().findByText(/إن لم تغيّر شيئًا فسيُعدّ الملف نفسه/)).toBeInTheDocument();
    await make();
    await waitFor(() => expect(dialog().queryByRole('button', { name: 'جهّز ملف البنك' })).toBeNull());
    expect(files).toEqual([{ language: 'AR', transfer_id: transfer.id }]);
    await user.keyboard('{Escape}');

    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    await user.selectOptions(await dialog().findByLabelText(/^ما يصرفه الملف/), 'WAGES');
    await make();
    expect(await dialog().findByText(/بتاريخ صرف .*2026.*وقد يصرف البنك الملفين/)).toBeInTheDocument();
    // Nothing is confirmed by itself: the box is empty, and the first request did not carry it.
    expect(dialog().getByRole('checkbox', { name: /^أعلم أن ملف البنك/ })).not.toBeChecked();
    expect(files[1]).not.toHaveProperty('acknowledge_bank_file');
    await make();
    expect(dialog().getByText('ضع علامة على هذا الإقرار أولًا.')).toBeInTheDocument();
    expect(files).toHaveLength(2);
    await user.click(dialog().getByRole('checkbox', { name: /^أعلم أن ملف البنك/ }));
    await make();
    await waitFor(() => expect(files).toHaveLength(3));
    expect(files[2]).toEqual({ language: 'AR', transfer_id: transfer.id, wage_type: 'WAGES', acknowledge_bank_file: true });
    await waitFor(() => expect(transfer.file_wage_type).toBe('WAGES'));
  });

  it('made by somebody else after the form was opened: the question names the day of that file (q1171-2)', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    const make = await dialog().findByRole('button', { name: 'جهّز ملف البنك' });
    Object.assign(transfer, { file_exported_at: '2026-12-29T08:00:00Z', file_value_date: '2026-12-30', file_wage_type: 'WAGES' });
    await user.click(make);
    expect(await dialog().findByText(/بتاريخ صرف .*2026/)).toBeInTheDocument();
  });

  it('a file for another day, made while the form was open, is asked about and not made again unseen (q1162-8)', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    Object.assign(transfer, { file_exported_at: '2026-12-29T08:00:00Z', file_value_date: '2099-01-04', file_wage_type: 'WAGES' });
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'ملف البنك' }));
    const make = await dialog().findByRole('button', { name: 'جهّز ملف البنك' });
    transfer.file_value_date = '2098-01-05';
    await user.click(make);
    expect(await dialog().findByText(/بتاريخ صرف .*2098/)).toBeInTheDocument();
  });

  it('with his own salary in the file somebody else marks it paid; cancelling asks about the file first', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(0, 2), COLLEAGUE);
    transfer.file_exported_at = '2026-12-29T08:00:00Z';
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    expect(await screen.findByText(/^راتبك أنت في ملف البنك لهذه الدفعة/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تسجيل الصرف' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'خيارات الدفعة رقم 1' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدفعة' }));
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), 'الملف فيه خطأ في المبلغ');
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    expect(dialog().getByText('ضع علامة على هذا الإقرار أولًا.')).toBeInTheDocument();
    expect(transfer.state).toBe('PREPARED');
    await user.click(dialog().getByRole('checkbox', { name: /^أعلم أن ملف البنك/ }));
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    expect(await screen.findByText('أُلغيت الدفعة رقم 1.')).toBeInTheDocument();
  });

  it('a file made meanwhile: the server asks, and the form then shows the question', async () => {
    const api = setup();
    const transfer = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfer(transfer.id));
    await user.click(await screen.findByRole('button', { name: 'خيارات الدفعة رقم 1' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إلغاء الدفعة' }));
    await user.type(dialog().getByLabelText(/^سبب الإلغاء/), 'الملف فيه خطأ في المبلغ');
    transfer.file_exported_at = '2026-12-29T08:00:00Z';
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    await user.click(await dialog().findByRole('checkbox', { name: /^أعلم أن ملف البنك/ }));
    await user.click(dialog().getByRole('button', { name: 'إلغاء الدفعة' }));
    expect(await screen.findByText('أُلغيت الدفعة رقم 1.')).toBeInTheDocument();
  });
});

describe('the log of transfers', () => {
  it('filters in the address, opens one with its people and its history, and moves its day', async () => {
    const api = setup();
    transferPaidByColleague(api.db, api.run, api.slips.slice(4, 6), COLLEAGUE, { paid_on: `${api.run.month}-28`, reason: WHY, reference: 'TRX-2' });
    const waiting = preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE, api.db.today);
    const view = api.open(PAYROLL_PATHS.transfers());
    const table = await screen.findByRole('table', { name: 'سجل الدفعات' });
    expect(within(table).getAllByRole('row')).toHaveLength(3);
    await view.user.click(screen.getByRole('button', { name: 'تصفية' }));
    await view.user.selectOptions(screen.getByRole('combobox', { name: 'الحالة' }), 'PREPARED');
    expect(window.location.search).toBe('?state=PREPARED');
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2));
    await view.user.click(screen.getByRole('button', { name: 'إزالة التصفية: بانتظار الصرف' }));
    expect(window.location.search).toBe('');
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(3));
    await view.user.click(within(screen.getByRole('table')).getAllByText('موظفان')[0]!);
    expect(window.location.pathname).toBe(PAYROLL_PATHS.transfer(waiting.id));
    view.unmount();

    const { user } = api.open(PAYROLL_PATHS.transfer(waiting.id));
    const people = within(await screen.findByRole('region', { name: 'الموظفون' }));
    expect(people.getByRole('link', { name: api.nameOf(1) })).toBeInTheDocument();
    expect(screen.getByText('أُنشئت الدفعة')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'خيارات الدفعة رقم 2' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تغيير الموعد' }));
    await user.clear(dialog().getByLabelText(/^موعد الصرف/));
    await user.click(dialog().getByRole('button', { name: 'حفظ الموعد' }));
    expect(await screen.findByText('حُفظ موعد الدفعة رقم 2.')).toBeInTheDocument();
    expect(waiting.planned_on).toBeNull();
  });

  it('nothing yet, nothing with these filters, and a transfer that is not there', async () => {
    const api = setup();
    const first = api.open(PAYROLL_PATHS.transfers());
    expect(await screen.findByText('لا دفعات بعد')).toBeInTheDocument();
    first.unmount();
    const second = api.open(PAYROLL_PATHS.transfers('?way=CASH'));
    expect(await screen.findByText('لا دفعات بهذا البحث أو هذه التصفية.')).toBeInTheDocument();
    second.unmount();
    api.open(PAYROLL_PATHS.transfer('7f000000-0000-4000-8000-00000000ffff'));
    expect(await screen.findByText(/^لم نجد ما تبحث عنه/)).toBeInTheDocument();
  });

  it('searches by number, and "clear" empties the box', async () => {
    const api = setup();
    preparedByColleague(api.db, api.run, api.slips.slice(1, 2), COLLEAGUE);
    preparedByColleague(api.db, api.run, api.slips.slice(2, 3), COLLEAGUE);
    const { user } = api.open(PAYROLL_PATHS.transfers());
    await screen.findByRole('table', { name: 'سجل الدفعات' });
    const box = screen.getByRole('searchbox', { name: /^ابحث برقم الدفعة/ });
    await user.type(box, '#٢');
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2));
    expect(screen.getByText('#2')).toBeInTheDocument();
    expect(new URLSearchParams(window.location.search).get('q')).toBe('#٢');
    await user.type(box, '9');
    expect(await screen.findByText('لا دفعات بهذا البحث أو هذه التصفية.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'مسح التصفية' }));
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(3));
    expect(box).toHaveValue('');
  });

  it('the next rows are read when the end of the list comes into sight', async () => {
    let seen: (entries: Array<{ isIntersecting: boolean }>) => void = () => undefined;
    vi.stubGlobal('IntersectionObserver', class {
      constructor(callback: typeof seen) {
        seen = callback;
      }
      observe() {}
      disconnect() {}
    });
    const api = setup();
    for (let n = 0; n < 26; n += 1) Object.assign(preparedByColleague(api.db, api.run, api.slips.slice(1, 2), COLLEAGUE), { state: 'CANCELLED' });
    api.open(PAYROLL_PATHS.transfers());
    const table = await screen.findByRole('table', { name: 'سجل الدفعات' });
    expect(within(table).getAllByRole('row')).toHaveLength(26);
    act(() => seen([{ isIntersecting: true }]));
    await waitFor(() => expect(within(table).getAllByRole('row')).toHaveLength(27));
    vi.unstubAllGlobals();
  });

  it('a phone gets cards', async () => {
    setWidth(false);
    const api = setup();
    preparedByColleague(api.db, api.run, api.slips.slice(1, 3), COLLEAGUE, api.db.today);
    api.open(PAYROLL_PATHS.transfers());
    expect(within(await screen.findByRole('list', { name: 'سجل الدفعات' })).getAllByRole('listitem')).toHaveLength(1);
    expect(screen.queryByRole('table')).toBeNull();
  });
});
