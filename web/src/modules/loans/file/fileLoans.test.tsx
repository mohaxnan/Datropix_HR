import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { NOW, EVERY, at, choose, label, read, rowOf, setup as setupRun } from '@/modules/payroll/run/loans/loanTestKit';
import { renderScreen } from '@/test/fakeApi';
import { posts } from '@/test/lostAnswers';
import { decideChange } from '@/mocks/loansRules';
import { loansApi } from '../loansApi';
import { EmployeeLoans } from './EmployeeLoans';

vi.setConfig({ testTimeout: 30_000 });
const ALL = [...EVERY, PERMISSION.loansDisburse, PERMISSION.loansRequestOnBehalf];

async function setup({ extra = [], codes = ALL, of = 2, lost, prepare }: { /** Changes the loans before the screen reads them. */ prepare?: (api: Awaited<ReturnType<typeof setupRun>>) => void;  lost?: (request: Request) => boolean; extra?: RequestHandler[]; codes?: readonly string[]; of?: number } = {}) {
  const sent: Array<{ path: string; body: unknown }> = [];
  const note = http.post('*/v1/loans*', () => undefined);
  const watch = http.post('*/v1/loans/:id/:what', async ({ request, params }) => {
    sent.push({ path: String(params.what), body: await request.clone().json() });
    return undefined;
  });
  const api = await setupRun({ extra: () => [watch, note, ...extra], lost });
  prepare?.(api);
  const person = api.people.employees[of]!;
  const view = renderScreen(<EmployeeLoans person={{ ...person, active: true }} />, { client: api.client, permissions: grantedPermissions([...codes]) });
  return { ...api, ...view, person, sent };
}
const list = () => screen.findByRole('table', { name: /^سلف / });
const row = (id: string) => within(document.querySelector<HTMLElement>(`tr[data-loan="${id}"]`)!);
async function open(api: Awaited<ReturnType<typeof setup>>, id = api.long.id) {
  await list();
  await waitFor(() => expect(row(id).getByRole('button')).toBeEnabled());
  await api.user.click(row(id).getByRole('button'));
  return within(await screen.findByRole('dialog', { name: /السلفة$/ }));
}
const tab = (name: string) => screen.getByRole('tab', { name });
const asked = async (name: string) => within(await screen.findByRole('dialog', { name }));
/** The form of a new loan for him, with an amount and its months. */
async function request(api: Awaited<ReturnType<typeof setup>>) {
  await list();
  await api.user.click(await screen.findByRole('button', { name: 'إضافة سلفة' }));
  const form = within(await screen.findByRole('dialog'));
  await waitFor(() => expect(form.getByRole('combobox', { name: /نوع/ })).toBeEnabled());
  await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1200');
  await api.user.type(form.getByRole('textbox', { name: /عدد الأقساط/ }), '12');
  return { form, send: () => api.user.click(form.getByRole('button', { name: 'أرسل الطلب' })) };
}
const pdf = () => new File(['%PDF-1.7 synthetic'], 'receipt.pdf', { type: 'application/pdf' });

/** Opens the dialog of an early payment and writes one of 1,000.00. */
async function again(api: Awaited<ReturnType<typeof setup>>, file: File | null = pdf()) {
  const drawer = within(screen.getByRole('dialog', { name: /السلفة$/ }));
  await waitFor(() => expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeEnabled());
  await api.user.click(drawer.getByRole('button', { name: 'إضافة سداد مبكر' }));
  const form = within(await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' }));
  await waitFor(() => expect(form.getByLabelText(/الملاحظات|ملاحظة/)).toBeEnabled());
  await api.user.click(form.getByRole('radio', { name: /جزء|بعض/ }));
  await api.user.clear(form.getByRole('textbox', { name: /المبلغ/ }));
  await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1000');
  await api.user.type(form.getByLabelText(/^تاريخ/), '2026-12-20');
  await api.user.selectOptions(form.getByRole('combobox'), 'CASH');
  await api.user.type(form.getByLabelText(/الملاحظات|ملاحظة/), 'دفعها نقدًا');
  if (file) await api.user.upload(form.getByLabelText(/ملف السداد/), file);
  return { drawer, form, save: () => api.user.click(form.getByRole('button', { name: 'سجّل السداد' })) };
}
async function pay(api: Awaited<ReturnType<typeof setup>>, file: File | null = pdf()) {
  await open(api);
  await api.user.click(tab('السداد المبكر'));
  return again(api, file);
}
/** His own request to pay 1,000.00 early, already approved. */
async function approvedPayment(api: Awaited<ReturnType<typeof setup>>) {
  // The screen has read who is signed in.
  await list();
  await waitFor(() => expect(row(api.long.id).getByRole('button')).toBeEnabled());
  const signedIn = api.loans.meEmployeeId;
  api.loans.meEmployeeId = api.person.id;
  await loansApi.requestChange(api.client, api.long.id, { kind: 'SETTLE', amount: 100_000, effect: 'FEWER_INSTALLMENTS' });
  api.loans.meEmployeeId = signedIn;
  const change = api.loans.changes[0]!;
  decideChange(api.loans, change.id, true);
  return change;
}

describe('the list in his file', () => {
  it('has each loan with what is paid and left, its months, the way and the state, and a row for what was paid out', async () => {
    const api = await setup();
    await list();
    const cells = row(api.long.id).getAllByRole('cell').slice(0, 8).map((cell) => cell.textContent);
    expect(cells[0]).toContain('12,000.00');
    expect(cells[1]).toContain('500.00');
    expect(cells[2]).toContain('9,000.00');
    expect(cells[3]).toContain('3,000.00');
    expect(cells[4]).toBe(label(at(-6)));
    expect(cells[5]).toBe(label(at(17)));
    expect(cells[7]).toBe('قيد السداد');
    expect(row(api.long.id).getByText('تجهيز المنزل')).toBeInTheDocument();
    const payouts = within(screen.getByRole('table', { name: /^ما صُرف من سلف/ }));
    expect(payouts.getAllByRole('row')).toHaveLength(api.loans.loans.filter((loan) => loan.employee_id === api.person.id).length + 1);
  });

  it.each([
    ['skipped', -1],
    ['moved by some months', 3],
    ['as it was asked for', -2],
  ])('the first month was %s and then forgiven: the list and the drawer say the same month, that of the server (q1081-1, -2, -5)', async (_, month) => {
    const api = await setup({
      prepare: ({ long }) => {
        const [one] = long.installments;
        const part = (seq: number, due: number, version: number, status: 'CANCELLED' | 'FORGIVEN', state: 'RESCHEDULED' | 'FORGIVEN') => ({ ...one!, seq, due_month: at(due), schedule_version: version, status, state });
        Object.assign(long, {
          first_month: at(-2),
          status: 'COMPLETED',
          stage: 'FORGIVEN',
          completed_via: 'FORGIVEN',
          repaid: 0,
          forgiven: 100_000,
          outstanding: 0,
          next_installment: null,
          first_deduction_month: at(month),
          last_deduction_month: at(month + 1),
          installments: [part(1, -2, 1, 'CANCELLED', 'RESCHEDULED'), part(2, -1, 1, 'CANCELLED', 'RESCHEDULED'), part(3, month, 2, 'FORGIVEN', 'FORGIVEN'), part(4, month + 1, 2, 'FORGIVEN', 'FORGIVEN')],
        });
      },
    });
    await list();
    const cells = row(api.long.id).getAllByRole('cell').map((cell) => cell.textContent);
    expect(cells.slice(4, 6)).toEqual([label(at(month)), label(at(month + 1))]);
    const drawer = await open(api);
    const fact = (name: string) => drawer.getByText(name, { selector: 'dt' }).nextElementSibling;
    expect(fact('بداية الخصم')).toHaveTextContent(label(at(month)));
    expect(fact('آخر شهر')).toHaveTextContent(label(at(month + 1)));
  });

  it('is not there without the right to read loans, and only read without the right to manage them', async () => {
    const none = await setup({ codes: [PERMISSION.employeeRead] });
    await waitFor(() => expect(none.container.querySelector('section')).toBeNull());
    none.unmount();
    const api = await setup({ codes: [PERMISSION.employeeRead, PERMISSION.loansRead] });
    const drawer = await open(api);
    expect(await screen.findByText(/لا تملك صلاحية إدارة السلف/)).toBeInTheDocument();
    expect(drawer.queryByRole('button', { name: 'إضافة كفيل أو وصف' })).toBeNull();
    await api.user.click(tab('جدولة السلفة'));
    expect(within(rowOf(at(1))).queryByRole('button')).toBeNull();
    await api.user.click(tab('السداد المبكر'));
    expect(await drawer.findByText('لا سداد مبكر')).toBeInTheDocument();
    expect(drawer.queryByRole('button', { name: 'إضافة سداد مبكر' })).toBeNull();
  });

  it('nobody changes his own loan', async () => {
    const api = await setup({ of: 0 });
    await list();
    expect(await screen.findByText(/سلفتك|سلفك/)).toBeInTheDocument();
    const mine = api.loans.loans.find((loan) => loan.employee_id === api.person.id)!;
    const drawer = await open(api, mine.id);
    expect(drawer.queryByRole('button', { name: 'إضافة كفيل أو وصف' })).toBeNull();
    await api.user.click(tab('السداد المبكر'));
    expect(drawer.queryByRole('button', { name: 'إضافة سداد مبكر' })).toBeNull();
  });

  it('says when nobody has a loan, and when the list cannot be read', async () => {
    const empty = await setup({ of: 6 });
    expect(await screen.findByText('لا سلف لهذا الموظف')).toBeInTheDocument();
    empty.unmount();
    await setup({ extra: [http.get('*/v1/loans', () => HttpResponse.error())] });
    expect(await screen.findByRole('alert')).toBeInTheDocument();
  });

  it('a new request carries the guarantors as written, its due date and its files, which are no signed paper', async () => {
    const bodies: unknown[] = [];
    const api = await setup({ extra: [http.post('*/v1/loans', async ({ request }) => void bodies.push(await request.clone().json()))] });
    const { form, send } = await request(api);
    await api.user.type(form.getByRole('textbox', { name: /أسماء الكفلاء/ }), 'كفيل أول، كفيل ثانٍ');
    expect(form.getAllByText(/يقرؤها|يراها|تظهر/).length).toBeGreaterThan(0);
    expect(await form.findByText('يدويًا خارج النظام', { exact: false })).toBeInTheDocument();
    await send();
    // By hand it needs its day, and says so before anything is sent.
    expect(form.getByLabelText(/^تاريخ استحقاق الصرف/)).toHaveAccessibleDescription(/هذا الحقل مطلوب|مطلوب/);
    expect(bodies).toEqual([]);
    await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    fireEvent.change(form.getByTestId('attachments-file'), { target: { files: [pdf()] } });
    await form.findAllByText('receipt.pdf');
    await waitFor(() => expect(api.files.files.at(-1)!.record.status).not.toBe('AWAITING_UPLOAD'));
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(bodies).toEqual([expect.objectContaining({ employee_id: api.person.id, guarantor_names: 'كفيل أول، كفيل ثانٍ', payout_way: 'OUTSIDE', payout_due_on: '2026-12-20', file_ids: [expect.any(String)] })]);
    const made = api.loans.loans.at(-1)!;
    expect(api.files.files.at(-1)!.record).toMatchObject({ owner_type: 'loan_request_file', owner_id: made.id });
    await waitFor(() => expect(row(made.id).getByText('بانتظار الاعتماد', { exact: false })).toBeInTheDocument());
    const drawer = await open(api, made.id);
    expect(drawer.getByText(/ · لم تُصرف بعد$/)).toBeInTheDocument();
    expect(await drawer.findByRole('button', { name: /ملفات الطلب: / })).toBeInTheDocument();
    expect(drawer.getByRole('button', { name: /الأوراق الموقّعة: / })).toHaveTextContent(/^الأوراق الموقّعة /);
  });

  it('a loan that is paid with the run has no due date', async () => {
    const api = await setup();
    api.loans.types.forEach((type) => Object.assign(type, { payout_ways: ['IN_RUN', 'OUTSIDE'], default_payout: 'IN_RUN' }));
    const { form, send } = await request(api);
    expect(await form.findByRole('radio', { name: /^مع مسير الرواتب/ })).toBeChecked();
    expect(form.queryByLabelText(/^تاريخ استحقاق الصرف/)).toBeNull();
    await api.user.click(form.getByRole('radio', { name: /^يدويًا/ }));
    await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), '2030-12-20');
    await send();
    expect(form.getByLabelText(/^تاريخ استحقاق الصرف/)).toHaveAccessibleDescription(/سنتين/);
    await api.user.click(form.getByRole('radio', { name: /^مع مسير الرواتب/ }));
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans.at(-1)).toMatchObject({ payout_way: 'IN_RUN', payout_due_on: null });
  });

  it('a request whose answer is lost is looked up, and is there once (q1029-1)', async () => {
    const api = await setup({ lost: posts('/v1/loans') });
    const before = api.loans.loans.length;
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans).toHaveLength(before + 1);
    // Before it is approved nothing is left to pay, in the list and in the drawer (q1029-11).
    const drawer = await open(api, api.loans.loans.at(-1)!.id);
    expect(drawer.getByText('المبلغ المتبقي').nextElementSibling).toHaveTextContent(/^—$/);
  });

  it('a request that never arrived says so and is sent again; while it is not known nothing is sent', async () => {
    let down = true;
    let blind = false;
    let tries = 0;
    const api = await setup({
      extra: [
        http.post('*/v1/loans', () => {
          tries += 1;
          if (!down) return undefined;
          blind = true;
          return HttpResponse.error();
        }),
        http.get('*/v1/loans', () => (blind ? HttpResponse.error() : undefined)),
      ],
    });
    const before = api.loans.loans.length;
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await send();
    expect(await form.findByText(/ولا نعرف هل أُرسل الطلب/)).toBeInTheDocument();
    await api.user.click(form.getByRole('button', { name: 'تحقّق هل أُرسل' }));
    expect(tries).toBe(1);
    blind = false;
    await api.user.click(await form.findByRole('button', { name: 'تحقّق هل أُرسل' }));
    expect(await form.findByText(/وتأكدنا أن الطلب لم يُرسل/)).toBeInTheDocument();
    down = false;
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(tries).toBe(2);
    expect(api.loans.loans).toHaveLength(before + 1);
  });
});

describe('a request that is left without knowing whether it was sent (q1029-7)', () => {
  const LOOK = 'تحقّق هل أُرسل';
  async function left(codes?: readonly string[]) {
    const line = { blind: false };
    const api = await setup({ codes, lost: (request) => posts('/v1/loans')(request) && (line.blind = true), extra: [http.get('*/v1/loans', () => (line.blind ? HttpResponse.error() : undefined))] });
    const before = api.loans.loans.length;
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await send();
    await form.findByText(/ولا نعرف هل أُرسل الطلب/);
    return { api, line, form, before };
  }
  const openNew = async (api: Awaited<ReturnType<typeof setup>>) => {
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سلفة' }));
    return within(await screen.findByRole('dialog'));
  };

  it('closed and opened again: it starts with looking, and the request is there once', async () => {
    const { api, line, form, before } = await left();
    await api.user.click(form.getByRole('button', { name: 'إلغاء' }));
    const next = await openNew(api);
    expect(next.queryByRole('button', { name: 'أرسل الطلب' })).toBeNull();
    await api.user.click(next.getByRole('button', { name: LOOK }));
    line.blind = false;
    await api.user.click(await next.findByRole('button', { name: LOOK }));
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans).toHaveLength(before + 1);
    expect(Object.keys(window.sessionStorage)).toEqual([]);
  });

  it('the page is left and opened again', async () => {
    const { api, line, before } = await left();
    api.unmount();
    line.blind = false;
    renderScreen(<EmployeeLoans person={{ ...api.person, active: true }} />, { client: api.client, permissions: grantedPermissions(ALL) });
    const next = await openNew(api);
    await api.user.click(next.getByRole('button', { name: LOOK }));
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans).toHaveLength(before + 1);
  });

  it('the loans of before cannot be read: nothing is sent', async () => {
    let blind = false;
    let tries = 0;
    const api = await setup({ extra: [http.post('*/v1/loans', () => void (tries += 1)), http.get('*/v1/loans', () => (blind ? HttpResponse.error() : undefined))] });
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    blind = true;
    await send();
    expect(await form.findByRole('alert')).toBeInTheDocument();
    expect(tries).toBe(0);
  });

  it('who may not see his loans reads that nothing can be checked, before he sends again', async () => {
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'test', request_id: 'r', details: [] } }, { status: 403 });
    const api = await setup({ codes: [PERMISSION.employeeRead, PERMISSION.loansRequestOnBehalf, PERMISSION.loansDisburse], lost: posts('/v1/loans'), extra: [http.get('*/v1/loans', denied)] });
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سلفة' }));
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByRole('combobox', { name: /نوع/ })).toBeEnabled());
    await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1200');
    await api.user.type(form.getByRole('textbox', { name: /عدد الأقساط/ }), '12');
    expect(form.getByText(/^12 قسطًا من /)).toBeInTheDocument();
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await api.user.click(form.getByRole('button', { name: 'أرسل الطلب' }));
    expect(await form.findByText(/ولا تملك صلاحية رؤية سلف هذا الموظف/)).toBeInTheDocument();
    await api.user.click(form.getByRole('button', { name: 'إلغاء' }));
    const next = await openNew(api);
    expect(next.getByText(/ولا تملك صلاحية رؤية سلف هذا الموظف/)).toBeInTheDocument();
    expect(next.getByRole('button', { name: 'أرسل الطلب' })).toBeInTheDocument();
  });
});

describe('the drawer without a run', () => {
  it('changes the schedule; what an open run holds says so, and that the run is calculated again', async () => {
    const api = await setup();
    await open(api);
    await api.user.click(tab('جدولة السلفة'));
    await waitFor(() => expect(read(NOW)[3]).toBe('قيد الانتظارفي مسير لم يُرسل بعد'));
    await choose(api.user, NOW, 'تخطّي');
    // Nothing else is saved on another schedule meanwhile.
    await api.user.click(tab('السداد المبكر'));
    expect(screen.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeDisabled();
    await api.user.click(screen.getByRole('button', { name: 'حفظ التغيير' }));
    expect(await screen.findByText(/كان أحد الأقساط في مسير لم يُرسل بعد/)).toBeInTheDocument();
    await api.user.click(tab('جدولة السلفة'));
    expect(read(NOW)).toEqual(['0.00', expect.any(String), NOW.slice(0, 4), 'تم تخطيها']);
  });

  it('what a sent run holds has no actions, and the later months have (K6)', async () => {
    const api = await setup();
    api.run.status = 'REVIEWED';
    await open(api);
    await api.user.click(tab('جدولة السلفة'));
    await waitFor(() => expect(read(NOW)[3]).toBe('قيد الانتظارفي مسير أُرسل'));
    expect(within(rowOf(NOW)).queryByRole('button')).toBeNull();
    await choose(api.user, at(1), 'تخطّي');
    await api.user.click(screen.getByRole('button', { name: 'حفظ التغيير' }));
    expect(await screen.findByText('حُفظ جدول السلفة.')).toBeInTheDocument();
  });

  it('adds a guarantor beside those of the request, with who and when, and says that it stands already', async () => {
    const api = await setup();
    api.long.guarantor_names = 'كفيل الطلب';
    const drawer = await open(api);
    const names = () => within(drawer.getByRole('group', { name: 'أسماء الكفلاء' }));
    expect(names().getByText('كفيل الطلب')).toBeInTheDocument();
    const add = async (text: string) => {
      await api.user.click(await drawer.findByRole('button', { name: 'إضافة كفيل أو وصف' }));
      const form = await asked('إضافة إلى السلفة');
      if (text) await api.user.type(form.getByRole('textbox', { name: /كفلاء آخرون/ }), text);
      await api.user.click(form.getByRole('button', { name: 'إضافة' }));
      return form;
    };
    const empty = await add('');
    expect(empty.getByText('اكتب اسم كفيل أو وصفًا.')).toBeInTheDocument();
    await api.user.type(empty.getByRole('textbox', { name: /كفلاء آخرون/ }), 'كفيل لاحق');
    await api.user.click(empty.getByRole('button', { name: 'إضافة' }));
    expect(await screen.findByText('أُضيف إلى السلفة.')).toBeInTheDocument();
    expect(names().getByText('كفيل الطلب')).toBeInTheDocument();
    expect(names().getByText('كفيل لاحق').parentElement).toHaveTextContent(`أضافه ${api.people.employees[0]!.full_name_ar}`);
    const again = await add('كفيل لاحق');
    expect(await again.findByText('هذا النص مضاف إلى السلفة من قبل.')).toBeInTheDocument();
  });
});

describe('early payments', () => {
  it('is recorded with its notes and file, and the file opens from its name (K8)', async () => {
    const api = await setup();
    const { drawer, save } = await pay(api);
    await save();
    const payment = within((await drawer.findByRole('heading', { level: 4 })).closest('section')!);
    expect(payment.getByText('دفعها نقدًا')).toBeInTheDocument();
    expect(payment.getByText(new RegExp(`سجّله ${api.people.employees[0]!.full_name_ar}`))).toBeInTheDocument();
    expect(await payment.findByText('receipt.pdf')).toBeInTheDocument();
    expect(api.sent.filter(({ path }) => path === 'settle')).toHaveLength(1);
    await api.user.click(tab('جدولة السلفة'));
    expect(await screen.findByText(/سُجّل سداد مبكر/)).toBeInTheDocument();
  });

  it('a file of another kind is refused before the payment is recorded', async () => {
    const api = await setup();
    const { form, save } = await pay(api, new File(['hello'], 'receipt.pdf', { type: 'application/pdf' }));
    await save();
    expect(await form.findByText(/الملف تالف/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);
  });

  it('when only the file fails, it says that the payment is recorded', async () => {
    const api = await setup({ extra: [http.post('*/v1/files', () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }))] });
    const { drawer, save } = await pay(api);
    await save();
    expect(await screen.findByText(/سُجّل السداد، لكن لم يُرفع الملف/)).toBeInTheDocument();
    expect(await drawer.findByRole('button', { name: /^إضافة ملف/ })).toBeInTheDocument();
    expect(api.sent.filter(({ path }) => path === 'settle')).toHaveLength(1);
  });
});

describe('an early payment whose answer is lost (q1029-1)', () => {
  const payments = (api: Awaited<ReturnType<typeof setup>>) => api.loans.settlements.get(api.long.id) ?? [];
  const settled = (api: Awaited<ReturnType<typeof setup>>) => api.sent.filter(({ path }) => path === 'settle');

  it('without a request: it is found, its file goes to it, and it is there once', async () => {
    const api = await setup({ lost: posts('/settle') });
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    expect(settled(api)).toHaveLength(1);
    expect(api.files.files.at(-1)!.record).toMatchObject({ owner_type: 'loan_settlement', owner_id: payments(api)[0]!.id });
  });

  it('with an approved request: it is found, and the request is closed by it', async () => {
    const api = await setup({ lost: posts('/settle') });
    const change = await approvedPayment(api);
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    expect(change.status).toBe('APPLIED');
  });

  it('the same amount was paid before: the earlier payment is not taken for this one', async () => {
    let down = false;
    const api = await setup({ extra: [http.post('*/v1/loans/:id/settle', () => (down ? HttpResponse.error() : undefined))] });
    const first = await pay(api, null);
    await first.save();
    await first.drawer.findByRole('heading', { level: 4 });
    down = true;
    const second = await again(api, null);
    await second.save();
    expect(await second.form.findByText(/وتأكدنا أن شيئًا لم يُسجَّل/)).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    down = false;
    await second.save();
    await waitFor(() => expect(payments(api)).toHaveLength(2));
  });

  it('not readable: the button only looks, until it is known', async () => {
    let blind = false;
    const api = await setup({
      lost: (request) => posts('/settle')(request) && (blind = true),
      extra: [http.get('*/v1/loans/:id/settlements', () => (blind ? HttpResponse.error() : undefined))],
    });
    const { drawer, form, save } = await pay(api);
    await save();
    expect(await form.findByText(/ولا نعرف هل سُجّل/)).toBeInTheDocument();
    expect(form.queryByRole('button', { name: 'سجّل السداد' })).toBeNull();
    await api.user.click(form.getByRole('button', { name: 'تحقّق هل سُجّل' }));
    expect(settled(api)).toHaveLength(1);
    blind = false;
    await api.user.click(await form.findByRole('button', { name: 'تحقّق هل سُجّل' }));
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(settled(api)).toHaveLength(1);
    expect(payments(api)).toHaveLength(1);
  });

  it('only the answer of the upload is lost: the files are read, and nothing is said to be missing (q1029-4)', async () => {
    const api = await setup({ lost: (request) => request.method === 'PUT' && request.url.endsWith('/content') });
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(screen.queryByText(/لم يُرفع الملف/)).toBeNull();
  });
});

describe('a dialog that is left without knowing whether the payment is recorded (q1029-1)', () => {
  const payments = (api: Awaited<ReturnType<typeof setup>>) => api.loans.settlements.get(api.long.id) ?? [];
  const settled = (api: Awaited<ReturnType<typeof setup>>) => api.sent.filter(({ path }) => path === 'settle');
  const LOOK = 'تحقّق هل سُجّل';
  const reopened = async () => within(await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' }));
  /** The payment is recorded, its answer is lost, and the payments cannot be read either. */
  async function left() {
    const line = { blind: false };
    const api = await setup({
      lost: (request) => posts('/settle')(request) && (line.blind = true),
      extra: [http.get('*/v1/loans/:id/settlements', () => (line.blind ? HttpResponse.error() : undefined))],
    });
    const { drawer, form, save } = await pay(api);
    await save();
    await form.findByText(/ولا نعرف هل سُجّل/);
    return { api, line, drawer, form };
  }

  it('closed and opened again: it starts with looking, two presses look twice, and the payment is there once', async () => {
    const { api, line, drawer, form } = await left();
    await api.user.click(form.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeEnabled());
    await api.user.click(drawer.getByRole('button', { name: 'إضافة سداد مبكر' }));
    const next = await reopened();
    expect(next.queryByRole('button', { name: 'سجّل السداد' })).toBeNull();
    expect(next.getByRole('textbox', { name: /المبلغ/ })).toHaveValue('1000.00');
    await api.user.click(next.getByRole('button', { name: LOOK }));
    line.blind = false;
    await api.user.click(await next.findByRole('button', { name: LOOK }));
    expect(await screen.findByText(/^سُجّل السداد، لكن ملفه لم يُرفع/)).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    expect(settled(api)).toHaveLength(1);
    // Nothing is open any more: the next one is a new payment.
    await api.user.click(drawer.getByRole('button', { name: 'إضافة سداد مبكر' }));
    expect(await (await reopened()).findByRole('button', { name: 'سجّل السداد' })).toBeInTheDocument();
  });

  it('closing reads the loan and its payments again', async () => {
    const { api, line, drawer, form } = await left();
    line.blind = false;
    await api.user.click(form.getByRole('button', { name: 'إلغاء' }));
    expect(await drawer.findByRole('heading', { level: 4 })).toBeInTheDocument();
  });

  it('the page is left and opened again: it still starts with looking', async () => {
    const { api, line } = await left();
    api.unmount();
    line.blind = false;
    renderScreen(<EmployeeLoans person={{ ...api.person, active: true }} />, { client: api.client, permissions: grantedPermissions(ALL) });
    await open(api);
    await api.user.click(tab('السداد المبكر'));
    const add = await screen.findByRole('button', { name: 'إضافة سداد مبكر' });
    await waitFor(() => expect(add).toBeEnabled());
    await api.user.click(add);
    await api.user.click((await reopened()).getByRole('button', { name: LOOK }));
    expect(await screen.findByText(/^سُجّل السداد، لكن ملفه لم يُرفع/)).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
  });

  it('a payment that arrives after the look: the next try is refused, and it is found (q1029-8)', async () => {
    let held: Parameters<typeof loansApi.settle>[2] | null = null;
    let through = false;
    let looked = false;
    const api: Awaited<ReturnType<typeof setup>> = await setup({
      extra: [
        http.post('*/v1/loans/:id/settle', async ({ request }) => {
          if (through) return undefined;
          held = (await request.clone().json()) as typeof held;
          return HttpResponse.error();
        }),
        http.get('*/v1/loans/:id/settlements', () => void (looked = held !== null)),
        http.get('*/v1/loans/:id', async () => {
          if (!looked || through) return undefined;
          through = true;
          await loansApi.settle(api.client, api.long.id, held!);
          return undefined;
        }),
      ],
    });
    const { form, save } = await pay(api, null);
    await save();
    await form.findByText(/وتأكدنا أن شيئًا لم يُسجَّل/);
    await waitFor(() => expect(payments(api)).toHaveLength(1));
    await save();
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'سداد مبكر للسلفة' })).toBeNull());
    expect(payments(api)).toHaveLength(1);
  });

  it('what the server refused is not kept: the next dialog is a new payment', async () => {
    const api = await setup({ extra: [http.post('*/v1/loans/:id/settle', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'test', request_id: 'r', details: [] } }, { status: 403 }))] });
    const { save } = await pay(api, null);
    await save();
    await waitFor(() => expect(settled(api)).toHaveLength(1));
    await waitFor(() => expect(Object.keys(window.sessionStorage)).toEqual([]));
  });
});

describe('the requests behind an early payment (q1029-2)', () => {
  it('not readable: a payment is not offered, says why, and a retry brings it back', async () => {
    let broken = true;
    const api = await setup({ extra: [http.get('*/v1/loans/:id/change-requests', () => (broken ? new HttpResponse(null, { status: 500 }) : undefined))] });
    const drawer = await open(api);
    await api.user.click(tab('السداد المبكر'));
    expect(await drawer.findByText(/^تعذّرت قراءة طلبات الموظف، /)).toBeInTheDocument();
    expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeDisabled();
    broken = false;
    await api.user.click(drawer.getByRole('button', { name: 'اقرأ الطلبات مرة أخرى' }));
    await waitFor(() => expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeEnabled());
  });
});

describe('a loan that is paid by hand', () => {
  it('takes a due date, which stands in the list, and its history says what it was', async () => {
    const api = await setup({ of: 3 });
    const waits = api.loans.loans.find((loan) => loan.employee_id === api.person.id)!;
    const drawer = await open(api, waits.id);
    const due = async (day: string) => {
      await api.user.click(await drawer.findByRole('button', { name: 'تغيير طريقة الصرف' }));
      const form = within(await screen.findByRole('dialog', { name: /طريقة صرف/ }));
      await api.user.clear(form.getByLabelText(/^تاريخ استحقاق الصرف/));
      if (day) await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), day);
      await api.user.click(form.getByRole('button', { name: 'حفظ' }));
    };
    await due('2027-12-20');
    expect(await screen.findByText('حُفظ تاريخ استحقاق الصرف.')).toBeInTheDocument();
    expect(waits.payout_due_on).toBe('2027-12-20');
    expect(screen.getByText('لم تُصرف بعد')).toBeInTheDocument();
    await due('');
    expect(await screen.findByText('أُزيل تاريخ استحقاق الصرف.')).toBeInTheDocument();
    await api.user.click(tab('جدولة السلفة'));
    expect(await screen.findByText(/^حُدّد تاريخ استحقاق الصرف/)).toBeInTheDocument();
    expect(screen.getByText(/^أُزيل تاريخ استحقاق الصرف، وكان/)).toBeInTheDocument();
  });
});
