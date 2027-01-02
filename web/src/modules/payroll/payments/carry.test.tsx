import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { readFacts } from '@/modules/approvals/requestFacts';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { carrySalary, trackRun } from '@/mocks/paymentsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { SalaryAnswer } from '@/modules/me/SalaryAnswer';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import type { WpsFile } from '../payrollTypes';
import { inTab, nextSalaryOf, paidOut, type RunPaymentItem, withChanged, type RunPayments } from './paymentsModel';
import { BankFileResult, EarlierSalaries } from './paymentsUi';
import { openNotes } from '../run/runPageTestKit';

// An unpaid salary goes with the next one, beside its net (T-0150 slice 3, spec 16 §6 and §9.6).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollReportRead]);
const REASON = 'الحساب البنكي غير صالح هذا الشهر';

/** Last month is locked and followed; this month's run is open (DRAFT): the next salary. */
function setup() {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.status === 'LOCKED')!;
  const next = db.runs.find((one) => one.status !== 'LOCKED' && one.legal_entity_id === run.legal_entity_id && one.month > run.month)!;
  trackRun(db, run);
  const slips = db.payslips.get(run.id)!;
  const nameOf = (index: number) => people.employees.find((one) => one.id === slips[index]!.employee_id)!.full_name_ar;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const open = (path: string) => {
    window.history.replaceState(null, '', path);
    return renderScreen(<PayrollRoutePage />, { client, permissions: HR });
  };
  return { db, run, next, slips, nameOf, client, open, placeOf: (index: number) => db.places.get(slips[index]!.id) };
}
const dialog = () => within(screen.getByRole('dialog'));

beforeEach(() => {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the rules', () => {
  const runs = [
    { id: 'a', legal_entity_id: 'e', month: '2026-11', status: 'LOCKED' },
    { id: 'b', legal_entity_id: 'e', month: '2026-12', status: 'REVIEWED' },
    { id: 'c', legal_entity_id: 'e', month: '2027-01', status: 'DRAFT' },
    { id: 'x', legal_entity_id: 'other', month: '2026-12', status: 'DRAFT' },
  ];
  it('the next salary is the earliest later open run of the same legal entity', () => {
    expect(nextSalaryOf(runs, runs[0]!)).toEqual({ kind: 'open', month: '2027-01' });
    expect(nextSalaryOf(runs.slice(0, 2), runs[0]!)).toEqual({ kind: 'closed' });
    expect(nextSalaryOf(runs, runs[2]!)).toEqual({ kind: 'none' });
  });
  it('what is paid out = net (never below zero) + the earlier salaries', () => {
    expect(paidOut(500_000, [{ amount: 300_000 }])).toBe(800_000);
    expect(paidOut(-15_000, [{ amount: 300_000 }])).toBe(300_000);
    expect(paidOut(500_000, undefined)).toBe(500_000);
  });
  it('a carried salary stands under "with a later salary", paid there or not', () => {
    const item = { status: 'DUE', carried: { run_id: 'c', month: '2027-01', fixed: false } } as RunPaymentItem;
    expect([inTab(item, 'later'), inTab(item, 'due'), inTab(item, 'all')]).toEqual([true, false, true]);
    expect(inTab({ ...item, status: 'HANDED_OVER' }, 'later')).toBe(true);
    expect(inTab({ ...item, carried: null }, 'due')).toBe(true);
  });
  it('an answer also changes the rows of earlier months', () => {
    const row = (id: string, status: RunPaymentItem['status']) => ({ payslip_id: id, status }) as RunPaymentItem;
    const list = { items: [row('1', 'DUE')], earlier: [row('9', 'DUE')], summary: {} } as unknown as RunPayments;
    const answer = { items: [], earlier: [row('9', 'HANDED_OVER')], summary: { changed: true } } as unknown as RunPayments;
    expect(withChanged(list, answer).earlier?.[0]?.status).toBe('HANDED_OVER');
  });
  it('the approver reads both facts of the request', () => {
    const { rows } = readFacts('payroll_run', { month: '2026-12', net_total: 100_000, earlier_salary_people: 2, earlier_salary_total: 600_000 });
    expect(rows.map((one) => one.key)).toEqual(expect.arrayContaining(['earlier_salary_people', 'earlier_salary_total']));
  });
});

describe('on the payments page', () => {
  it('offers paying now first, then puts him with the next salary and shows where he is', async () => {
    const api = setup();
    const { user } = api.open(PAYROLL_PATHS.payments(api.run.id, 'due'));
    await user.click(await screen.findByRole('button', { name: new RegExp(`^اجعله مع الراتب القادم ${api.nameOf(1)}`) }, { timeout: 10_000 }));
    expect(dialog().getByText(/يصل متأخرًا. الأفضل أن تصرفه الآن/)).toBeInTheDocument();
    expect(await dialog().findByText(/في سطر مستقل. لا يدخل في صافي/)).toBeInTheDocument();
    // Paying now is offered first, and opens the record of the same person.
    await user.click(dialog().getByRole('button', { name: 'اصرفه الآن' }));
    expect(await screen.findByRole('dialog', { name: new RegExp(`^تسجيل صرف راتب .*: ${api.nameOf(1)}`) })).toBeInTheDocument();
    await user.keyboard('{Escape}');

    await user.click(screen.getByRole('button', { name: new RegExp(`^اجعله مع الراتب القادم ${api.nameOf(1)}`) }));
    await user.click(await dialog().findByRole('button', { name: /^مع راتب / }));
    expect(dialog().getByText('اكتب السبب في 10 أحرف على الأقل.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^لماذا لا يُصرف الآن/), REASON);
    await user.click(dialog().getByRole('button', { name: /^مع راتب / }));
    expect(await screen.findByText(/^جُعل مع الراتب القادم: 1/)).toBeInTheDocument();
    expect(api.placeOf(1)?.carry).toEqual({ to: api.next.id });

    // Its own tile and tab; the row names the later month and can be taken back.
    await user.click(screen.getByRole('button', { name: /^مع راتب لاحق \(1\)/ }));
    const row = within(screen.getByRole('row', { name: new RegExp(api.nameOf(1)) }));
    expect(row.getByText('مع راتب لاحق')).toBeInTheDocument();
    expect(row.getByText(/^مع راتب (?!لاحق)/)).toBeInTheDocument();
    await user.click(row.getByRole('button', { name: new RegExp(`^اصرفه في شهره ${api.nameOf(1)}`) }));
    await user.type(dialog().getByLabelText(/^سبب التراجع/), 'وصل رقم الحساب الصحيح');
    await user.click(dialog().getByRole('button', { name: 'أعده إلى شهره' }));
    expect(await screen.findByText(/^أُعيد من الراتب القادم: 1/)).toBeInTheDocument();
    expect(api.placeOf(1)?.carry).toBeNull();
  });

  it('says before sending that the next salary was sent already (NO_OPEN_RUN)', async () => {
    const api = setup();
    api.next.status = 'REVIEWED';
    const { user } = api.open(PAYROLL_PATHS.payments(api.run.id, 'due'));
    await user.click(await screen.findByRole('button', { name: new RegExp(`^اجعله مع الراتب القادم ${api.nameOf(1)}`) }, { timeout: 10_000 }));
    expect(await dialog().findByText(/أُرسل للموافقة أو أُقفل، ولا يقبل إضافة. اصرف هذا المبلغ وحده الآن/)).toBeInTheDocument();
    expect(dialog().queryByRole('button', { name: /^مع راتب|^مع الراتب القادم/ })).toBeNull();
  });

  it('the later run was sent meanwhile: taking back is refused with the month (CARRY_FIXED)', async () => {
    const api = setup();
    carrySalary(api.db, api.slips[2]!);
    const { user } = api.open(PAYROLL_PATHS.payments(api.run.id, 'later'));
    await user.click(await screen.findByRole('button', { name: new RegExp(`^اصرفه في شهره ${api.nameOf(2)}`) }, { timeout: 10_000 }));
    api.next.status = 'REVIEWED';
    await user.type(within(await screen.findByRole('dialog')).getByLabelText(/^سبب التراجع/), 'وصل رقم الحساب الصحيح');
    await user.click(dialog().getByRole('button', { name: 'أعده إلى شهره' }));
    expect(await dialog().findByText(new RegExp(`^${api.nameOf(2)}: راتب .* أُرسل للموافقة أو أُقفل، فلا يُتراجع عن هذا`))).toBeInTheDocument();
    expect(api.placeOf(2)?.carry).toEqual({ to: api.next.id });
  });
});

describe('on the later run', () => {
  it('the run page names them with their month, apart from the totals, and HR can take one back', async () => {
    const api = setup();
    carrySalary(api.db, api.slips[1]!);
    const { user } = api.open(PAYROLL_PATHS.run(api.next.id));
    await openNotes(user);
    const block = within(await screen.findByRole('region', { name: 'من أشهر سابقة' }, { timeout: 15_000 }));
    expect(block.getByText(/^مع هذا الراتب يُصرف أيضًا .* لـ 1 من الموظفين عن أشهر سابقة/)).toBeInTheDocument();
    expect(block.getAllByText(api.nameOf(1))).not.toHaveLength(0);
    expect(block.getByText(/^راتب .*، لم يُصرف في وقته$/)).toBeInTheDocument();
    await user.click(block.getByRole('button', { name: new RegExp(`^اصرفه في شهره ${api.nameOf(1)}`) }));
    await user.type(dialog().getByLabelText(/^سبب التراجع/), 'وصل رقم الحساب الصحيح');
    await user.click(dialog().getByRole('button', { name: 'أعده إلى شهره' }));
    expect(await screen.findByText('أُعيد الراتب إلى شهره، وهو مستحق فيه من جديد.')).toBeInTheDocument();
    await waitFor(() => expect(api.placeOf(1)?.carry).toBeNull());
  });
});

describe('the paper and the bank file', () => {
  it('the payslip shows the earlier salary under the net and what is paid out', async () => {
    const api = setup();
    renderScreen(<EarlierSalaries net={500_000} earlier={[{ run_id: 'r', month: '2026-11', amount: 300_000 }]} />, { client: api.client });
    expect(await screen.findByText(/^راتب .*، لم يُصرف في وقته$/)).toBeInTheDocument();
    expect(screen.getByText('المبلغ الذي يُصرف')).toBeInTheDocument();
    expect(screen.getByText(/^8,000\.00/)).toBeInTheDocument();
  });

  it('the bank file names who goes with a later salary', async () => {
    const api = setup();
    const file: WpsFile = { file_name: 'x.csv', content_type: 'text/csv', content: '', record_count: 0, total_amount: 0, skipped: [{ employee_id: 'e', employee_code: 'E0007', reason: 'WITH_LATER_SALARY' }] };
    renderScreen(<BankFileResult file={file} />, { client: api.client });
    expect(await screen.findByText(/^يُصرف مع راتب لاحق \(1\)/)).toBeInTheDocument();
  });

  it('counts people with every Arabic plural form, and names those left out when the page knows them (walk 10, s4)', async () => {
    const api = setup();
    const left = (n: number) => ({ employee_id: `e${n}`, employee_code: `E00${n}`, reason: 'NO_IBAN' as const });
    const file = (record_count: number, skipped: number): WpsFile => ({
      file_name: 'x.csv',
      content_type: 'text/csv',
      content: '',
      record_count,
      total_amount: 100,
      skipped: Array.from({ length: skipped }, (_, n) => left(n)),
    });
    const first = renderScreen(<BankFileResult file={file(9, 2)} names={new Map([['e0', 'سالم']])} />, { client: api.client });
    expect(await screen.findByText(/^نُزِّل ملف البنك \(حماية الأجور\): 9 موظفين، بإجمالي/)).toBeInTheDocument();
    expect(screen.getByText('لم يدخل الملف موظفان:')).toBeInTheDocument();
    expect(screen.getByText(/^سالم/)).toBeInTheDocument();
    expect(screen.getByText('E001')).toBeInTheDocument();
    first.unmount();
    renderScreen(<BankFileResult file={file(11, 1)} />, { client: api.client });
    expect(await screen.findByText(/^نُزِّل ملف البنك \(حماية الأجور\): 11 موظفًا، بإجمالي/)).toBeInTheDocument();
    expect(screen.getByText('لم يدخل الملف موظف واحد:')).toBeInTheDocument();
  });

  it('the employee reads both on his own payslip: the earlier salary under the net, and that a salary goes later', async () => {
    const api = setup();
    renderScreen(
      <>
        <SalaryAnswer
          slip={{ run_id: 'r2', month: '2026-12', net_amount: 500_000, payment: { status: 'DUE', paid_on: null, method: null, earlier: [{ run_id: 'r1', month: '2026-11', amount: 300_000 }] } }}
        />
        <SalaryAnswer slip={{ run_id: 'r1', month: '2026-11', payment: { status: 'DUE', paid_on: null, method: null, carried: { run_id: 'r2', month: '2026-12', fixed: false } } }} />
      </>,
      { client: api.client },
    );
    expect(await screen.findByText(/^راتب .*، لم يُصرف في وقته$/)).toBeInTheDocument();
    expect(screen.getByText(/^8,000\.00/)).toBeInTheDocument();
    expect(screen.getByText(/^لم يُصرف هذا الراتب في وقته، وسيُصرف مع راتب /)).toBeInTheDocument();
  });

  it('nothing is drawn without earlier salaries', async () => {
    const api = setup();
    renderScreen(
      <>
        <p>قسيمة</p>
        <EarlierSalaries net={1} earlier={[]} />
      </>,
      { client: api.client },
    );
    expect(await screen.findByText('قسيمة')).toBeInTheDocument();
    expect(screen.queryByText('المبلغ الذي يُصرف')).toBeNull();
  });
});
