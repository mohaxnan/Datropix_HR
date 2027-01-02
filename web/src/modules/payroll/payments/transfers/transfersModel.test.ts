import { describe, expect, it } from 'vitest';
import { type BlockPerson, type RunPaymentBlock, type Transfer, fieldErrors, paidBody, paidPercent, paidWithout, payableOf, problemsOf, readChoose, readTransferFilters, refusedBy, stepsOf, transferSearch, transfersQuery, wholeProblem } from './transfersModel';

const person = (id: string, part: Partial<BlockPerson> = {}): BlockPerson => ({ payslip_id: `p-${id}`, version: 0, status: 'DUE', transfer_id: null, is_own: false, problems: [], amount: 100, employee: { employee_id: id }, ...part }) as BlockPerson;
const sum = (people: number) => ({ people, amount: people * 100 });

describe('a block', () => {
  it.each([
    [0, 10, 0],
    [1, 1000, 1],
    [1, 3, 33],
    [999, 1000, 99],
    [10, 10, 100],
    [0, 0, 0],
  ])('%i of %i people paid is %i %%: never 100 while somebody is left, never 0 once one is paid', (paid, all, percent) => {
    expect(paidPercent({ paid: sum(paid), to_pay: sum(all) })).toBe(percent);
  });

  it('takes whom a new transfer may take: due, in no transfer, and not the reader himself', () => {
    const block = { people: [person('a'), person('b', { transfer_id: 't' }), person('c', { status: 'HANDED_OVER' }), person('d', { is_own: true })] } as RunPaymentBlock;
    expect(payableOf(block).map(({ payslip_id }) => payslip_id)).toEqual(['p-a']);
  });

  it('names what is missing only of who is not paid', () => {
    const block = { people: [person('a', { problems: ['NO_ACCOUNT', 'NO_ID_NUMBER'] }), person('b', { problems: ['NO_ACCOUNT'], status: 'HANDED_OVER' })] } as RunPaymentBlock;
    expect(problemsOf({ blocks: [block] }).map(({ kind, people }) => [kind, people.length])).toEqual([['NO_ACCOUNT', 1], ['NO_ID_NUMBER', 1]]);
  });

  it('reads the way from the address, and nothing else', () => {
    expect(readChoose('?choose=CASH')).toBe('CASH');
    expect(readChoose('?choose=GOLD')).toBeNull();
  });
});

describe('"it was paid"', () => {
  const days = { today: '2027-01-02', monthStart: '2026-12-01' };
  it('needs a day of the month or later, not after today, and a reason of ten characters', () => {
    expect(paidBody({ paid_on: '', reason: ' ', reference: '' }, days).errors).toHaveProperty('paid_on', 'form.required');
    expect(paidBody({ paid_on: '2027-01-03', reason: 'عن طريق البنك', reference: '' }, days).errors).toEqual({ paid_on: 'payments.error.FUTURE_DATE' });
    expect(paidBody({ paid_on: '2026-11-30', reason: 'عن طريق البنك', reference: '' }, days).errors).toEqual({ paid_on: 'payments.error.DATE_BEFORE_MONTH' });
    expect(paidBody({ paid_on: '2026-12-31', reason: 'قصير', reference: 'x'.repeat(61) }, days).errors).toMatchObject({ reason: expect.any(String), reference: 'form.tooLong' });
    expect(paidBody({ paid_on: '2026-12-31', reason: ' عن طريق البنك ', reference: ' ' }, days).paid).toEqual({ paid_on: '2026-12-31', reason: 'عن طريق البنك', reference: null });
  });

  it('puts what the server refuses at its field, at the whole, or at a person', () => {
    expect(fieldErrors([{ field: 'paid.paid_on', code: 'FUTURE_DATE' }, { field: 'planned_on', code: 'OUT_OF_RANGE' }])).toEqual({ paid_on: 'payments.error.FUTURE_DATE', planned_on: 'transfers.error.OUT_OF_RANGE' });
    expect(fieldErrors([{ field: 'planned_on', code: 'PAST_DATE' }])).toEqual({ planned_on: 'transfers.error.PAST_DATE' });
    expect(wholeProblem([{ field: 'state', code: 'CANCELLED' }])).toBe('transfers.refused.CANCELLED');
    expect(wholeProblem([{ field: 'people', code: 'OWN_SALARY' }])).toBe('transfers.refused.OWN_SALARY');
    expect(wholeProblem([{ field: 'payslips[0]', code: 'STALE' }])).toBeNull();
    const sent = [person('a'), person('b')];
    expect([...refusedBy([{ field: 'payslips[1]', code: 'IN_TRANSFER' }, { field: 'people[z]', code: 'LOAN_REPAID' }, { field: 'payslips[9]', code: 'STALE' }], sent)]).toEqual([['b', 'IN_TRANSFER'], ['z', 'LOAN_REPAID']]);
  });
});

describe('a transfer that is marked paid', () => {
  it('leaves out every salary of the caller himself, also of an earlier month (q1162-5)', () => {
    const own = person('me', { is_own: true });
    expect(paidWithout({ people: 3, amount: 300 }, [own, { ...own, payslip_id: 'p-old' }, person('a')])).toEqual({ own: 2, ownAmount: 200, people: 1, amount: 100, onlyOwn: false });
    expect(paidWithout({ people: 2, amount: 200 }, [own, { ...own, payslip_id: 'p-old' }]).onlyOwn).toBe(true);
    expect(paidWithout({ people: 1, amount: 100 }, [])).toEqual({ own: 0, ownAmount: 0, people: 1, amount: 100, onlyOwn: false });
  });
});

describe('the log', () => {
  it('reads its filters from the address and sends only what is set', () => {
    const run = '90000000-0000-4000-8000-000000000001';
    const filters = readTransferFilters(`?q=%20%23%D9%A1%D9%A2%20&run=${run}&way=CASH&state=NEW&from=2026-12-01&to=2026-02-30&month=2026-13`);
    expect(filters).toEqual({ q: '#١٢', run, entity: '', group: '', month: '', way: 'CASH', state: '', from: '2026-12-01', to: '' });
    expect(transfersQuery(filters)).toEqual({ q: '#12', run_id: run, way: 'CASH', from: '2026-12-01' });
    expect(transferSearch({ ...filters, q: '' })).toBe(`?run=${run}&way=CASH&from=2026-12-01`);
    expect(transfersQuery({ ...filters, q: 'فرع ٢' }).q).toBe('فرع ٢');
    expect(transferSearch({})).toBe('');
  });

  it('tells the steps of a transfer, the newest first', () => {
    const transfer = { created_at: '2026-12-28T08:00:00Z', file_exported_at: '2026-12-29T08:00:00Z', paid_at: '2026-12-30T08:00:00Z', cancelled_at: null } as Transfer;
    expect(stepsOf(transfer).map(({ kind }) => kind)).toEqual(['PAID', 'EXPORTED', 'CREATED']);
  });
});
