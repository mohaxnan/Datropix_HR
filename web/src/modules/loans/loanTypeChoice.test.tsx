import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { seedLoanEntities } from '@/mocks/loanEntityHandlers';
import type { LoansDb } from '@/mocks/loansHandlers';
import { MOCK_LEGAL_ENTITIES } from '@/mocks/peopleData';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LoansPage, MyLoansPage } from './LoansPages';
import { requestRefusal } from './loansModel';
import { ALL, HR, mockApi } from './loans.testApi';

// A request is for one of the company's types that are offered, and every loan shows what the company calls it (T-0279 S4).

beforeEach(() => window.history.replaceState(null, '', '/'));

const [FIRST, SECOND] = MOCK_LEGAL_ENTITIES.map(({ id }) => id) as [string, string];
const refuse = (status: number, details: Array<{ field: string; code: string }>) =>
  HttpResponse.json({ error: { code: status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'x', request_id: 'r', details } }, { status });

async function ask({ staff = false, extra = [], prepare }: { staff?: boolean; extra?: RequestHandler[]; prepare?: (db: ReturnType<typeof mockApi>['db']) => void } = {}) {
  const sent: Array<Record<string, unknown>> = [];
  const spy = http.post('*/v1/loans', async ({ request }) => void sent.push((await request.clone().json()) as Record<string, unknown>));
  const api = mockApi([spy, ...extra], HR); // Somebody with no other loan: no consent is asked for.
  seedLoanTypes(api.db, api.db.loans[0]!);
  prepare?.(api.db);
  const view = renderScreen(staff ? <LoansPage /> : <MyLoansPage />, { client: api.client, permissions: ALL });
  await view.user.click(await screen.findByRole('button', { name: staff ? 'سلفة لموظف' : 'طلب سلفة' }));
  const form = within(await screen.findByRole('dialog'));
  const type = form.getByRole('combobox', { name: /^النوع/ });
  const names = () => within(type).getAllByRole('option').map((option) => option.textContent);
  const send = async () => {
    await view.user.type(form.getByLabelText(/المبلغ بالريال/), '100');
    await view.user.type(form.getByLabelText(/عدد الأقساط/), '1');
    await waitFor(() => expect(form.getByRole('button', { name: 'أرسل الطلب' })).toBeEnabled());
    await view.user.click(form.getByRole('button', { name: 'أرسل الطلب' }));
  };
  return { ...api, ...view, sent, form, type, names, send };
}

describe('the type of a request', () => {
  it.each([['his own', false], ['for an employee', true]])('offers only what can be asked for and says what it is: %s', async (_whose, staff) => {
    const { names, form, people, type, user } = await ask({ staff });
    if (staff) {
      expect(type).toBeDisabled();
      await user.selectOptions(await form.findByRole('combobox', { name: /^الموظف/ }), people.employees.find((one) => one.status === 'ACTIVE' && one.legal_entity_id === FIRST)!.id);
    }
    await waitFor(() => expect(names()).toEqual(['سلفة', 'سلفة على الراتب', 'سلفة السيارة']));
    await user.selectOptions(type, 'سلفة السيارة');
    expect(form.getByText('لشراء سيارة، بعد موافقة المدير المالي.')).toBeInTheDocument();
  });

  it('is sent with the rule it follows', async () => {
    const { db, sent, type, user, names, send } = await ask();
    await waitFor(() => expect(names()).toContain('سلفة السيارة'));
    await user.selectOptions(type, 'سلفة السيارة');
    await send();
    await waitFor(() => expect(sent.length).toBeGreaterThan(0));
    expect(sent[0]).toMatchObject({ kind: 'LOAN', loan_type_id: db.types[2]!.names.id });
  });

  /** The car loan is off in the second legal entity and the marriage loan is on only there. */
  const inSecond = (db: LoansDb) => {
    seedLoanEntities(db);
    db.entities.types.set(`${db.types[3]!.names.id} ${SECOND}`, { stopped: false, payout: null, version: 1 });
  };
  const asking = () => {
    const asked: string[] = [];
    return { asked, spy: http.get('*/v1/loan-types', ({ request }) => void asked.push(new URL(request.url).search)) };
  };

  it('for an employee: those of his legal entity, read again when another one is chosen (q1019-3)', async () => {
    const { asked, spy } = asking();
    const { people, form, names, user } = await ask({ staff: true, extra: [spy], prepare: inSecond });
    const of = (entity: string) => people.employees.find((one) => one.status === 'ACTIVE' && one.legal_entity_id === entity)!.id;
    const [here, there] = [of(FIRST), of(SECOND)];
    const employee = await form.findByRole('combobox', { name: /^الموظف/ });
    await user.selectOptions(employee, there);
    await waitFor(() => expect(names()).toEqual(['سلفة', 'سلفة على الراتب', 'سلفة الزواج']));
    await user.selectOptions(employee, here);
    await waitFor(() => expect(names()).toEqual(['سلفة', 'سلفة على الراتب', 'سلفة السيارة']));
    expect(asked).toEqual(['', `?employee_id=${there}`, `?employee_id=${here}`]);
  });

  it('for himself: those of his own legal entity, also when he reads the loan settings (q1019-3)', async () => {
    const { asked, spy } = asking();
    const { db, names } = await ask({
      extra: [spy],
      prepare: (now) => {
        inSecond(now);
        now.people.employees.find(({ id }) => id === now.meEmployeeId)!.legal_entity_id = SECOND;
      },
    });
    await waitFor(() => expect(names()).toEqual(['سلفة', 'سلفة على الراتب', 'سلفة الزواج']));
    expect(asked).toEqual([`?employee_id=${db.meEmployeeId}`]);
  });

  it('an advance that the policy holds back is not offered', async () => {
    const { names } = await ask({ prepare: (db) => (db.advanceEnabled = false) });
    await waitFor(() => expect(names()).toEqual(['سلفة', 'سلفة السيارة']));
  });

  it('turned off meanwhile: said at the field, and no other type is taken for him', async () => {
    const { db, form, type, user, names, send, sent } = await ask();
    await waitFor(() => expect(names()).toContain('سلفة السيارة'));
    await user.selectOptions(type, 'سلفة السيارة');
    db.types[2]!.stopped_at = '2027-01-01T00:00:00Z';
    await send();
    expect(await form.findByText('أوقفت الشركة هذا النوع. اختر نوعًا آخر.')).toBeInTheDocument();
    await waitFor(() => expect(names()).toEqual(['اختر النوع', 'سلفة', 'سلفة على الراتب']));
    expect(type).toHaveValue('');
    expect(type).toBeInvalid();
    await user.click(form.getByRole('button', { name: 'أرسل الطلب' }));
    expect(sent).toEqual([]);
  });

  it('cannot be read: the request waits, and trying again works', async () => {
    let fail = true;
    const { form, user, names } = await ask({ extra: [http.get('*/v1/loan-types', () => (fail ? HttpResponse.error() : undefined))] });
    expect(await form.findByRole('alert')).toHaveTextContent('تعذّر تحميل أنواع السلف');
    expect(form.getByRole('button', { name: 'أرسل الطلب' })).toBeDisabled();
    fail = false;
    await user.click(form.getByRole('button', { name: 'أعد المحاولة' }));
    await waitFor(() => expect(names()).toContain('سلفة السيارة'));
  });

  it('none is offered: said, and nothing can be sent', async () => {
    const { form } = await ask({ prepare: (db) => db.types.splice(0) });
    expect(await form.findByText('لا يوجد نوع سلفة متاح للطلب الآن.')).toBeInTheDocument();
    expect(form.getByRole('button', { name: 'أرسل الطلب' })).toBeDisabled();
  });

  it('a rule of the policy about the whole request has its sentence', async () => {
    const { form, names, send } = await ask({ extra: [http.post('*/v1/loans', () => refuse(409, [{ field: 'eligibility', code: 'PROBATION' }]))] });
    await waitFor(() => expect(names()).toContain('سلفة'));
    await send();
    expect(await form.findByText('لا تُطلب سلفة خلال فترة التجربة.')).toBeInTheDocument();
  });
});

describe('why a request is refused', () => {
  const fields = (field: string, code: string, checks?: Parameters<typeof requestRefusal>[1]) => requestRefusal({ details: [{ field, code }] }, checks).fields;
  it('names the type, whatever the field of the server', () => {
    expect(fields('kind', 'OTHER_KIND')).toEqual({ loan_type_id: 'request.error.typeChanged' });
    expect(fields('loan_type_id', 'NOT_FOUND')).toEqual({ loan_type_id: 'request.error.typeGone' });
    expect(fields('eligibility', 'ADVANCE_DISABLED')).toEqual({ loan_type_id: 'request.policy.ADVANCE_DISABLED' });
  });

  it('says that the basic wage is zero, which limit was passed, or only that one was', () => {
    const over = (limit: number) => [{ code: 'MAX_WAGE_MULTIPLE', outcome: 'FAIL', limit } as const];
    expect(fields('principal', 'ABOVE_MAX', over(0)).amount).toBe('request.policy.WAGE_ZERO');
    expect(fields('principal', 'ABOVE_MAX', over(500)).amount).toBe('request.policy.MAX_WAGE_MULTIPLE');
    expect(fields('principal', 'ABOVE_MAX', [{ code: 'MAX_AMOUNT', outcome: 'FAIL', limit: 5 }]).amount).toBe('request.policy.MAX_AMOUNT');
    expect(fields('principal', 'ABOVE_MAX').amount).toBe('request.policy.ABOVE');
  });
});

describe('the name of the type', () => {
  it('stands in both lists and on the loan', async () => {
    const api = mockApi([], HR);
    seedLoanTypes(api.db, api.db.loans[0]!);
    const list = renderScreen(<LoansPage />, { client: api.client, permissions: ALL });
    expect(await screen.findByText(/سلفة السيارة/)).toBeInTheDocument();
    list.unmount();
    renderScreen(<LoanPage id={api.db.loans[0]!.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: /^Car loan/ })).toBeInTheDocument();
  });
});
