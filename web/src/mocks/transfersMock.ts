import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import { payGroupsOf, groupIdOfRun } from './payGroupsMock';
import { accountComplete, setDetails, storedDetails } from './payrollDetailsMock';
import { COLLEAGUE, type Facts, type Person, carriedOf, earlierOf, isOwn, isTracked, paidByColleague, placeOf, refused, runOfSlip, statusOf, step, summaryOfRun, versionOf } from './paymentsMock';
import type { PayrollDb } from './payrollHandlers';

/** The payment page of a run by way of payment, and its transfers (T-0261 S1): SYNTHETIC data, the contract's rules. */

type Way = Schemas['SalaryPaymentWay'];
type Leave = Schemas['TransferLeave'];
type Block = Schemas['RunPaymentBlock'];
type Transfer = Schemas['PayrollTransfer'];
type Input = Schemas['PayrollTransferInput'];
type Paid = Schemas['PayrollTransferPaid'];

export interface MockTransfer extends Omit<Transfer, 'people' | 'amount' | 'allowed_actions'> {
  /** The kind of the file made last: the server keeps it, and no answer says it. */
  file_wage_type: Schemas['WageType'] | null;
  slips: Array<{ slip: Payslip; gone: Leave | null; gone_at: string | null }>;
}

const ALL = new WeakMap<PayrollDb, MockTransfer[]>();
/** The transfers of one payroll db, the oldest first. */
export function transfersOf(db: PayrollDb): MockTransfer[] {
  const known = ALL.get(db);
  if (known) return known;
  const made: MockTransfer[] = [];
  ALL.set(db, made);
  return made;
}

const WAYS: readonly Way[] = ['WAGE_FILE', 'DIRECT', 'PAYROLL_CARD', 'ABROAD', 'CASH', 'NO_WAY', 'CHEQUE'];
const now = () => new Date().toISOString();
const MANY = 5000;

/** Those a transfer has; of a cancelled one those it had. */
export const slipsIn = (transfer: MockTransfer): Payslip[] => transfer.slips.filter(({ gone }) => !gone || (transfer.state === 'CANCELLED' && gone === 'CANCELLED')).map(({ slip }) => slip);
export const liveTransferOf = (db: PayrollDb, slip: Payslip): MockTransfer | undefined =>
  transfersOf(db).find((one) => one.state !== 'CANCELLED' && one.slips.some((entry) => entry.slip.id === slip.id && !entry.gone));

/** A bank file of a transfer was made: whom it left out leaves the transfer too. */
export function fileMade(transfer: MockTransfer, leftOut: readonly Payslip[], file: { day: string; wageType: Schemas['WageType'] }): void {
  transfer.file_exported_at = now();
  transfer.file_value_date = file.day;
  transfer.file_wage_type = file.wageType;
  if (leftOut.length === 0) return;
  for (const entry of transfer.slips) if (!entry.gone && leftOut.includes(entry.slip)) Object.assign(entry, { gone: 'NOT_IN_FILE', gone_at: now() });
  transfer.version += 1;
}

/** How his file says he is paid now. */
function wayNow(db: PayrollDb, slip: Payslip): Way {
  const stored = storedDetails(db.people, slip.employee_id);
  if (stored.salary_destination === 'CASH') return 'CASH';
  if (!accountComplete(db.people, slip.employee_id)) return 'NO_WAY';
  if (stored.salary_destination === 'PAYROLL_CARD') return 'PAYROLL_CARD';
  if (stored.salary_destination === 'FOREIGN_BANK_ACCOUNT') return 'ABROAD';
  return stored.gosi_registered === false ? 'DIRECT' : 'WAGE_FILE';
}
function wayOf(db: PayrollDb, slip: Payslip): Way {
  const live = liveTransferOf(db, slip);
  if (live) return live.way;
  const method = placeOf(db, slip).open?.method;
  return method === 'CASH' ? 'CASH' : method === 'CHEQUE' ? 'CHEQUE' : wayNow(db, slip);
}

function problemsOf(db: PayrollDb, slip: Payslip): Schemas['PaymentProblem'][] {
  const found: Schemas['PaymentProblem'][] = [];
  const way = wayOf(db, slip);
  const person = db.people.employees.find((one) => one.id === slip.employee_id);
  if (wayNow(db, slip) === 'NO_WAY') found.push('NO_ACCOUNT');
  if (['WAGE_FILE', 'DIRECT', 'PAYROLL_CARD'].includes(way) && !person?.national_id && !person?.iqama_number) found.push('NO_ID_NUMBER');
  if (way === 'WAGE_FILE' && storedDetails(db.people, slip.employee_id).gosi_registered === null) found.push('REGISTRATION_UNKNOWN');
  if (liveTransferOf(db, slip)?.state === 'PREPARED' && wayNow(db, slip) !== way) found.push('OTHER_WAY_NOW');
  return found;
}

const sumOf = (slips: readonly Payslip[]) => ({ people: slips.length, amount: slips.reduce((sum, slip) => sum + slip.net_amount, 0) });

/** The caller's own salary went into its bank file. */
const ownInFile = (db: PayrollDb, transfer: MockTransfer) => transfer.file_exported_at !== null && slipsIn(transfer).some((slip) => isOwn(db, slip));

function shown(db: PayrollDb, transfer: MockTransfer): Transfer {
  const { people, amount } = sumOf(slipsIn(transfer));
  const actions: Transfer['allowed_actions'] =
    transfer.state === 'PREPARED' ? [...(ownInFile(db, transfer) ? [] : (['PAY'] as const)), 'CANCEL', 'CHANGE_DAY', ...(['CASH', 'ABROAD'].includes(transfer.way) ? [] : (['EXPORT'] as const))] : transfer.state === 'PAID' ? ['CANCEL'] : [];
  const { slips, ...rest } = transfer;
  const answer: Transfer & Partial<Pick<MockTransfer, 'file_wage_type'>> = { ...rest, people, amount, allowed_actions: slips.length > 0 ? actions : [] };
  delete answer.file_wage_type;
  return answer;
}

const inBlocks = (db: PayrollDb, run: PayrollRun): Payslip[] => [
  ...(db.payslips.get(run.id) ?? []).filter((slip) => slip.net_amount > 0 && !carriedOf(db, slip)),
  ...earlierOf(db, run),
];

export function blocksOf(db: PayrollDb, run: PayrollRun, facts: Facts): Schemas['RunPaymentBlocks'] {
  const own = db.payslips.get(run.id) ?? [];
  const tracked = isTracked(db, run);
  const all = tracked ? inBlocks(db, run) : [];
  const later = tracked ? own.filter((slip) => slip.net_amount > 0 && carriedOf(db, slip)) : [];
  const blocks = WAYS.flatMap((way): Block[] => {
    const slips = all.filter((slip) => wayOf(db, slip) === way).sort((a, b) => a.employee_code.localeCompare(b.employee_code));
    if (slips.length === 0) return [];
    const held = (slip: Payslip) => liveTransferOf(db, slip)?.state === 'PREPARED';
    const paid = slips.filter((slip) => ['HANDED_OVER', 'RECEIVED'].includes(statusOf(db, slip)));
    const denied = slips.filter((slip) => statusOf(db, slip) === 'NOT_RECEIVED');
    const prepared = slips.filter((slip) => statusOf(db, slip) === 'DUE' && held(slip));
    const rest = slips.filter((slip) => statusOf(db, slip) === 'DUE' && !held(slip));
    return [
      {
        way,
        state: paid.length === slips.length ? 'PAID' : paid.length + denied.length > 0 ? 'PARTLY' : 'NOT_PAID',
        to_pay: sumOf(slips),
        paid: sumOf(paid),
        not_received: sumOf(denied),
        prepared: sumOf(prepared),
        rest: sumOf(rest),
        people: slips.map((slip) => ({
          payslip_id: slip.id,
          version: versionOf(placeOf(db, slip)),
          run_id: slip.run_id,
          month: runOfSlip(db, slip)?.month ?? run.month,
          employee: facts(db, slip),
          amount: slip.net_amount,
          status: statusOf(db, slip),
          transfer_id: liveTransferOf(db, slip)?.id ?? null,
          problems: problemsOf(db, slip),
          is_own: isOwn(db, slip),
        })),
        transfers: transfersOf(db)
          .filter((one) => one.run_id === run.id && one.way === way && one.state !== 'CANCELLED')
          .reverse()
          .map((one) => shown(db, one)),
        may_transfer: !['NO_WAY', 'CHEQUE'].includes(way) && (way !== 'CASH' || db.cashExempt) && rest.some((slip) => !isOwn(db, slip)),
      },
    ];
  });
  return {
    run_id: run.id,
    month: run.month,
    state: summaryOfRun(db, run)!.state,
    totals: {
      blocks: sumOf(all),
      net_total: tracked ? own.reduce((sum, slip) => sum + slip.net_amount, 0) : 0,
      below_zero: sumOf(tracked ? own.filter((slip) => slip.net_amount < 0) : []),
      with_later: sumOf(later),
      earlier: sumOf(tracked ? earlierOf(db, run) : []),
    },
    blocks,
  };
}

function make(db: PayrollDb, run: PayrollRun, way: Way, slips: readonly Payslip[], by: Person, more: Partial<MockTransfer> = {}): MockTransfer {
  const list = transfersOf(db);
  const group = payGroupsOf(db).groups.find((one) => one.id === groupIdOfRun(db, run));
  const entity = MOCK_LEGAL_ENTITIES.find((one) => one.id === run.legal_entity_id);
  const transfer: MockTransfer = {
    id: `7f000000-0000-4000-8000-${String(list.length + 1).padStart(12, '0')}`,
    number: list.length + 1,
    run_id: run.id,
    month: run.month,
    legal_entity_id: run.legal_entity_id,
    legal_entity_name_ar: entity?.name_ar ?? 'الشركة',
    legal_entity_name_en: entity?.name_en ?? 'Company',
    pay_group_id: group?.id ?? groupIdOfRun(db, run),
    pay_group_name_ar: group?.name_ar ?? 'المجموعة الأساسية',
    pay_group_name_en: group?.name_en ?? null,
    way,
    state: 'PREPARED',
    recorded_singly: false,
    planned_on: null,
    paid_on: null,
    reference: null,
    reason: null,
    created_at: now(),
    created_by: by,
    paid_at: null,
    paid_by: null,
    cancelled_at: null,
    cancelled_by: null,
    cancel_reason: null,
    file_exported_at: null,
    file_value_date: null,
    file_wage_type: null,
    version: 1,
    ...more,
    slips: slips.map((slip) => ({ slip, gone: null, gone_at: null })),
  };
  list.push(transfer);
  return transfer;
}

/** `recordRunPayments` puts what it records into a transfer of each way. */
export function recordedSingly(db: PayrollDb, run: PayrollRun, slips: readonly Payslip[], paidOn: string, reference: string | null, by: Person): void {
  const ways = [...new Set(slips.map((slip) => wayOf(db, slip)))];
  const groups = ways.map((way) => ({ way, mine: slips.filter((slip) => wayOf(db, slip) === way) }));
  for (const { way, mine } of groups) make(db, run, way, mine, by, { state: 'PAID', recorded_singly: true, paid_on: paidOn, reference, paid_at: now(), paid_by: by });
}

/** Payments taken back one by one leave their transfer; the last one cancels it. */
export function undoneSingly(db: PayrollDb, slips: readonly Payslip[], reason: string, by: Person): void {
  for (const transfer of transfersOf(db)) {
    const mine = transfer.slips.filter((entry) => !entry.gone && slips.includes(entry.slip));
    if (mine.length === 0 || transfer.state !== 'PAID') continue;
    transfer.version += 1;
    const last = transfer.slips.filter((entry) => !entry.gone).length === mine.length;
    for (const entry of mine) Object.assign(entry, { gone: last ? 'CANCELLED' : 'UNDONE', gone_at: now() });
    if (last) Object.assign(transfer, { state: 'CANCELLED', cancelled_at: now(), cancelled_by: by, cancel_reason: reason });
  }
}

const METHOD = (way: Way) => (way === 'CASH' ? 'CASH' : 'BANK_TRANSFER') as Schemas['PayoutMethod'];

/** Somebody else marks people of one way paid, as one transfer. */
export function transferPaidByColleague(db: PayrollDb, run: PayrollRun, slips: readonly Payslip[], by: Person, paid: Paid): MockTransfer {
  const transfer = make(db, run, wayOf(db, slips[0]!), slips, by);
  for (const slip of slips) paidByColleague(db, run, slip, paid.paid_on);
  return Object.assign(transfer, { state: 'PAID', ...paid, paid_at: now(), paid_by: by });
}

/** Somebody else prepares a transfer (the demo, or the second browser of a test). */
export function preparedByColleague(db: PayrollDb, run: PayrollRun, slips: readonly Payslip[], by: Person, plannedOn: string | null = null): MockTransfer {
  return make(db, run, wayOf(db, slips[0]!), slips, by, { planned_on: plannedOn });
}

/** The demo: last month's salaries are paid in several ways, one way is paid as a whole and one transfer waits. */
export function seedTransfers(db: PayrollDb, run: PayrollRun): void {
  const slips = db.payslips.get(run.id) ?? [];
  const of = (...codes: string[]) => slips.filter(({ employee_code: code }) => codes.includes(code));
  for (const { employee_id: id } of slips.slice(0, -1)) setDetails(db.people, id, { gosi_registered: true });
  for (const { employee_id: id } of of('E1021', 'E1022', 'E1014')) setDetails(db.people, id, { gosi_registered: false });
  for (const { employee_id: id } of of('E1005', 'E1023', 'E1026')) setDetails(db.people, id, { salary_destination: 'PAYROLL_CARD', payroll_card_number: '0000000000001234' });
  for (const { employee_id: id } of of('E1027', 'E1029')) setDetails(db.people, id, { salary_destination: 'FOREIGN_BANK_ACCOUNT', foreign_account: '00000000005678' });
  for (const { employee_id: id } of of('E1025')) setDetails(db.people, id, { salary_destination: 'CASH' });
  const card = of('E1023', 'E1026');
  const waiting = of('E1009', 'E1011', 'E1013');
  if (card.length > 0) transferPaidByColleague(db, run, card, COLLEAGUE, { paid_on: run.period_end, reason: 'شُحنت بطاقات الراتب من موقع البنك', reference: 'TRX-901' });
  if (waiting.length > 0) preparedByColleague(db, run, waiting, COLLEAGUE, db.today);
}

export function transferHandlers(db: PayrollDb, facts: Facts): RequestHandler[] {
  const me = (): Person => {
    const { id, employee_code, full_name_ar, full_name_en } = db.people.employees[0]!;
    return { id, employee_code, full_name_ar, full_name_en };
  };
  const findRun = (id: unknown) => db.runs.find((run) => run.id === id);
  const find = (id: unknown) => transfersOf(db).find((one) => one.id === id);
  const result = (transfer: MockTransfer, leftOut: Person[] = []) => {
    const run = findRun(transfer.run_id)!;
    run.payment = summaryOfRun(db, run);
    return HttpResponse.json({ transfer: shown(db, transfer), left_out: leftOut, page: blocksOf(db, run, facts) } satisfies Schemas['PayrollTransferResult']);
  };
  const wrongPaid = (run: PayrollRun, { paid_on: day, reason, reference }: Paid, prefix: string) => [
    ...(day > db.today ? [{ field: `${prefix}paid_on`, code: 'FUTURE_DATE' }] : day < `${run.month}-01` ? [{ field: `${prefix}paid_on`, code: 'DATE_BEFORE_MONTH' }] : []),
    ...([...reason.trim()].length < 10 || [...reason].length > 300 ? [{ field: `${prefix}reason`, code: 'LENGTH' }] : []),
    ...([...(reference ?? '')].length > 60 ? [{ field: `${prefix}reference`, code: 'TOO_LONG' }] : []),
  ];
  function pay(transfer: MockTransfer, paid: Paid) {
    for (const slip of slipsIn(transfer)) {
      step(db, slip, 'me', { pay: { paid_on: paid.paid_on, method: METHOD(transfer.way), reference: paid.reference ?? null, method_reason: null, note: null } });
      db.loans?.paid(runOfSlip(db, slip)!, slip.employee_id, { paid_on: paid.paid_on, method: METHOD(transfer.way), reference: paid.reference ?? null });
    }
    Object.assign(transfer, { state: 'PAID', paid_on: paid.paid_on, reason: paid.reason, reference: paid.reference ?? null, paid_at: now(), paid_by: me() });
  }

  return [
    http.get('*/v1/payroll/runs/:runId/payment-blocks', ({ params }) => {
      const run = findRun(params.runId);
      if (!run) return refused(404);
      if (run.status !== 'LOCKED') return refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
      return HttpResponse.json(blocksOf(db, run, facts));
    }),
    http.get('*/v1/payroll/runs/:runId/payment-blocks/export', ({ params, request }) => {
      const run = findRun(params.runId);
      if (!run) return refused(404);
      const way = new URL(request.url).searchParams.get('way');
      if (!blocksOf(db, run, facts).blocks.some((block) => block.way === way)) return refused(400, [{ field: 'way', code: 'EMPTY' }]);
      const type = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
      return new HttpResponse(new Blob(['PK-mock'], { type }), { headers: { 'Content-Type': type } });
    }),
    http.post('*/v1/payroll/runs/:runId/transfers', async ({ params, request }) => {
      const run = findRun(params.runId);
      if (!run) return refused(404);
      if (run.status !== 'LOCKED') return refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
      if (!isTracked(db, run)) return refused(409, [{ field: 'status', code: 'NOT_TRACKED' }]);
      const input = (await request.json()) as Input;
      const sent = JSON.stringify(input);
      const known = db.paymentKeys.get(input.idempotency_key);
      if (known !== undefined && known !== sent) return refused(409, [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      if (known !== undefined) return result(transfersOf(db).at(-1)!);
      if (['NO_WAY', 'CHEQUE'].includes(input.way)) return refused(400, [{ field: 'way', code: 'NOT_ALLOWED' }]);
      if (input.way === 'CASH' && !db.cashExempt) return refused(400, [{ field: 'way', code: 'CASH_NOT_EXEMPT' }]);
      if (input.payslips.length === 0) return refused(400, [{ field: 'payslips', code: 'REQUIRED' }]);
      if (input.payslips.length > MANY) return refused(400, [{ field: 'payslips', code: 'TOO_MANY' }]);
      if (input.paid) {
        const wrong = wrongPaid(run, input.paid, 'paid.');
        if (wrong.length > 0) return refused(400, wrong);
      }
      if (input.planned_on && input.planned_on < `${run.month}-01`) return refused(400, [{ field: 'planned_on', code: 'OUT_OF_RANGE' }]);
      const here = [...(db.payslips.get(run.id) ?? []), ...earlierOf(db, run)];
      const chosen = input.payslips.map(({ payslip_id }) => here.find((slip) => slip.id === payslip_id));
      const unknown = chosen.flatMap((slip, index) => (slip ? [] : [{ field: `payslips[${index}]`, code: 'NOT_IN_RUN' }]));
      if (unknown.length > 0) return refused(400, unknown);
      const late = (chosen as Payslip[]).flatMap((slip, index) => {
        const status = statusOf(db, slip);
        const code =
          status === 'NOTHING_TO_PAY'
            ? status
            : status !== 'DUE'
              ? 'ALREADY_PAID'
              : liveTransferOf(db, slip)
                ? 'IN_TRANSFER'
                : carriedOf(db, slip) && slip.run_id === run.id
                  ? 'CARRIED'
                  : wayOf(db, slip) !== input.way
                    ? 'OTHER_WAY'
                    : versionOf(placeOf(db, slip)) !== input.payslips[index]!.expected_version
                      ? 'STALE'
                      : null;
        return code ? [{ field: `payslips[${index}]`, code }] : [];
      });
      if (late.length > 0) return refused(409, late);
      const others = (chosen as Payslip[]).filter((slip) => !isOwn(db, slip));
      if (others.length === 0) return refused(400, [{ field: 'payslips', code: 'OWN_SALARY' }]);
      const transfer = make(db, run, input.way, others, me(), { planned_on: input.planned_on ?? null });
      if (input.paid) pay(transfer, input.paid);
      db.paymentKeys.set(input.idempotency_key, sent);
      return result(transfer, others.length < chosen.length ? [me()] : []);
    }),
    http.get('*/v1/payroll/transfers', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const is = (name: string, value: string) => query.get(name) === null || query.get(name) === value;
      const day = (one: MockTransfer) => one.paid_on ?? one.planned_on ?? one.created_at.slice(0, 10);
      const q = (query.get('q') ?? '').trim().toLowerCase();
      if (q.length > 100) return refused(400, [{ field: 'q', code: 'TOO_LONG' }]);
      const says = (one: MockTransfer) => {
        const { number, pay_group_name_ar: ar, pay_group_name_en: en, reference } = shown(db, one);
        return String(number) === q.replace(/^#/, '') || [ar, en, reference].some((text) => text?.toLowerCase().includes(q));
      };
      const found = transfersOf(db)
        .filter(
          (one) =>
            is('run_id', one.run_id) && is('pay_group_id', one.pay_group_id) && is('legal_entity_id', one.legal_entity_id) && is('month', one.month) && is('way', one.way) && is('state', one.state) &&
            day(one) >= (query.get('from') ?? '') && day(one) <= (query.get('to') ?? '9999') && says(one),
        )
        .reverse();
      const limit = Number(query.get('limit') ?? 50);
      const from = Number(query.get('cursor') ?? 0);
      const more = from + limit < found.length;
      return HttpResponse.json({ items: found.slice(from, from + limit).map((one) => shown(db, one)), page: { has_more: more, next_cursor: more ? String(from + limit) : null } });
    }),
    http.get('*/v1/payroll/transfers/:id', ({ params }) => {
      const transfer = find(params.id);
      if (!transfer) return refused(404);
      return HttpResponse.json({
        transfer: shown(db, transfer),
        people: transfer.slips.map(({ slip, gone, gone_at: at }) => ({
          payslip_id: slip.id,
          run_id: slip.run_id,
          month: runOfSlip(db, slip)?.month ?? transfer.month,
          employee: facts(db, slip),
          amount: slip.net_amount,
          status: gone ? null : statusOf(db, slip),
          // eslint-disable-next-line datropix/logical-properties-only -- a field of the contract, not a style
          left: gone,
          left_at: at,
        })),
      } satisfies Schemas['PayrollTransferDetail']);
    }),
    http.patch('*/v1/payroll/transfers/:id', async ({ params, request }) => {
      const transfer = find(params.id);
      if (!transfer) return refused(404);
      const input = (await request.json()) as Schemas['PayrollTransferDayInput'];
      if (transfer.state !== 'PREPARED') return refused(409, [{ field: 'state', code: 'NOT_PREPARED' }]);
      if (input.expected_version !== transfer.version) return refused(409, [{ field: 'expected_version', code: 'STALE' }]);
      if (input.planned_on && input.planned_on < `${transfer.month}-01`) return refused(400, [{ field: 'planned_on', code: 'OUT_OF_RANGE' }]);
      transfer.planned_on = input.planned_on ?? null;
      transfer.version += 1;
      return result(transfer);
    }),
    http.post('*/v1/payroll/transfers/:id/pay', async ({ params, request }) => {
      const transfer = find(params.id);
      if (!transfer) return refused(404);
      const input = (await request.json()) as Schemas['PayrollTransferPayInput'];
      if (transfer.state !== 'PREPARED') return refused(409, [{ field: 'state', code: 'NOT_PREPARED' }]);
      if (input.expected_version !== transfer.version) return refused(409, [{ field: 'expected_version', code: 'STALE' }]);
      const wrong = wrongPaid(findRun(transfer.run_id)!, input.paid, 'paid.');
      if (wrong.length > 0) return refused(400, wrong);
      if (ownInFile(db, transfer)) return refused(409, [{ field: 'people', code: 'OWN_SALARY_IN_FILE' }]);
      const own = transfer.slips.filter(({ slip, gone }) => !gone && isOwn(db, slip));
      if (own.length === slipsIn(transfer).length) return refused(400, [{ field: 'people', code: 'OWN_SALARY' }]);
      for (const entry of own) Object.assign(entry, { gone: 'OWN_SALARY', gone_at: now() });
      pay(transfer, input.paid);
      transfer.version += 1;
      return result(transfer, own.length > 0 ? [me()] : []);
    }),
    http.post('*/v1/payroll/transfers/:id/cancel', async ({ params, request }) => {
      const transfer = find(params.id);
      if (!transfer) return refused(404);
      const input = (await request.json()) as Schemas['PayrollTransferCancelInput'];
      if (transfer.state === 'CANCELLED') return refused(409, [{ field: 'state', code: 'CANCELLED' }]);
      if (input.expected_version !== transfer.version) return refused(409, [{ field: 'expected_version', code: 'STALE' }]);
      if ([...input.reason.trim()].length < 10) return refused(400, [{ field: 'reason', code: 'LENGTH' }]);
      if (transfer.state === 'PREPARED' && transfer.file_exported_at && !input.acknowledge_bank_file) return refused(409, [{ field: 'acknowledge_bank_file', code: 'BANK_FILE_EXPORTED' }]);
      if (transfer.state === 'PAID') {
        if (slipsIn(transfer).some((slip) => isOwn(db, slip))) return refused(400, [{ field: 'people', code: 'OWN_SALARY' }]);
        const stuck = slipsIn(transfer).flatMap((slip) => {
          const code =
            statusOf(db, slip) === 'RECEIVED'
              ? placeOf(db, slip).receipt?.via === 'SIGNED_SHEET'
                ? 'RECEIPT_RECORDED'
                : 'RECEIVED_BY_EMPLOYEE'
              : db.loans?.repaid(runOfSlip(db, slip)!, slip.employee_id)
                ? 'LOAN_REPAID'
                : null;
          return code ? [{ field: `people[${slip.employee_id}]`, code }] : [];
        });
        if (stuck.length > 0) return refused(409, stuck);
        for (const slip of slipsIn(transfer)) {
          step(db, slip, 'me', { undo: input.reason });
          db.loans?.unpaid(runOfSlip(db, slip)!, slip.employee_id);
        }
      }
      for (const entry of transfer.slips) if (!entry.gone) Object.assign(entry, { gone: 'CANCELLED', gone_at: now() });
      Object.assign(transfer, { state: 'CANCELLED', cancelled_at: now(), cancelled_by: me(), cancel_reason: input.reason.trim(), version: transfer.version + 1 });
      return result(transfer);
    }),
  ];
}
