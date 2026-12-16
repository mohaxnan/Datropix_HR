import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { type MockRequest, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { type FormField, asApiObject } from './approvalsTypes';
import { MyRequestsPage } from './MyRequestsPage';
import { RequestDetailPage } from './RequestDetailPage';
import { factsSource } from './resubmitFacts';

vi.setConfig({ testTimeout: 20_000 });

const LOAN = { kind: 'LOAN', principal: 500_000, installment_count: 5 };
const FIELD = { key: 'f1', field_type: 'SHORT_TEXT', label_ar: 'السبب', label_en: 'Reason', required: true, max_length: 100 } as FormField;

/** My returned request, turned into the given type; `sent` keeps every resubmit body as the server gets it. */
function setup({
  code = 'loan',
  module = 'loans' as string | null,
  facts = LOAN as Record<string, unknown>,
  mayCancel = true,
  form = false,
  extra = [] as RequestHandler[],
} = {}) {
  const db = createApprovalsDb();
  const request = db.requests.find((candidate) => candidate.status === 'RETURNED') as MockRequest;
  const type = db.types.find((candidate) => candidate.id === request.request_type_id)!;
  Object.assign(type, { code, module, requester_can_cancel: mayCancel });
  Object.assign(request, { request_type_code: code, facts: asApiObject(facts) });
  if (form) Object.assign(request, { form_version: 1, form_fields: [FIELD], answers: { f1: 'قديم' } });
  const sent: Record<string, unknown>[] = [];
  const spy = http.post('*/v1/approvals/requests/:id/resubmit', async ({ request: call }) => {
    sent.push((await call.clone().json()) as Record<string, unknown>);
    return undefined;
  });
  const session = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: db.me })));
  const client = createMockApiClient([...extra, spy, session, ...createApprovalsHandlers(db)]);
  return { client, db, request, sent };
}

type Api = ReturnType<typeof setup>;
const open = (api: Api, locale: 'ar' | 'en' = 'ar') =>
  renderScreen(
    <SessionProvider>
      <RequestDetailPage id={api.request.id} />
    </SessionProvider>,
    { client: api.client, locale },
  );
const AS_IS = 'إعادة إرسال';
const EDIT = 'تعديل وإعادة إرسال';

describe('request facts come from the record on resubmit (T-0186)', () => {
  it('a built-in type: the facts are read only, none are sent, and the dialog says how to correct them', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: AS_IS }));
    const dialog = within(await screen.findByRole('dialog', { name: 'إعادة إرسال الطلب' }));
    expect(dialog.getByText('5,000.00')).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'إضافة تفصيل' })).toBeNull();
    expect(dialog.getAllByRole('textbox')).toHaveLength(1); // the comment
    expect(dialog.getByText(/فألغِ هذا الطلب من صفحته\. بعد الإلغاء قدّم طلب سلفة جديدًا/)).toBeInTheDocument();
    await user.type(dialog.getByRole('textbox'), 'المبلغ صحيح');
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await screen.findByText('أُعيد إرسال طلبك.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ comment: 'المبلغ صحيح' }]);
    expect(api.request).toMatchObject({ status: 'IN_APPROVAL', round: 2, facts: LOAN });
  });

  it('a company-defined type without a form keeps the editor and sends the new facts', async () => {
    const api = setup({ code: 'letters.salary', module: null, facts: { purpose: 'bank' } });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: EDIT }));
    const dialog = within(await screen.findByRole('dialog', { name: EDIT }));
    await user.clear(dialog.getByLabelText('القيمة'));
    await user.type(dialog.getByLabelText('القيمة'), 'embassy');
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await screen.findByText('أُعيد إرسال طلبك.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ comment: null, facts: { purpose: 'embassy' } }]);
    expect(api.request.facts).toEqual({ purpose: 'embassy' });
  });

  it.each([
    { name: 'company-defined', code: 'custom', module: null, facts: { f1: 'قديم' }, kept: {} },
    { name: 'built-in', code: 'loan', module: 'loans', facts: { ...LOAN, f1: 'قديم' }, kept: LOAN },
  ])('a $name type with a form: only the answers are corrected', async ({ code, module, facts, kept }) => {
    const api = setup({ code, module, facts, form: true });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: EDIT }));
    const dialog = within(await screen.findByRole('dialog', { name: EDIT }));
    expect(dialog.queryByRole('button', { name: 'إضافة تفصيل' })).toBeNull();
    expect(dialog.queryByText(/هذه التفاصيل من السجل نفسه/) !== null).toBe(module !== null);
    await user.clear(dialog.getByLabelText(/السبب/));
    await user.type(dialog.getByLabelText(/السبب/), 'جديد');
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await screen.findByText('أُعيد إرسال طلبك.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ comment: null, answers: { f1: 'جديد' } }]);
    expect(api.request.answers).toEqual({ f1: 'جديد' });
    expect(api.request.facts).toMatchObject(kept);
  });

  it.each([
    ['leave', /submit a new leave request/],
    ['attendance_correction', /new correction for the same day/],
    ['letter', /request a new letter/],
    ['loan_change', /If something is wrong, contact HR\. There is no page here yet/],
    ['discipline_penalty', /record the violation again/],
    ['eos_settlement', /the settlement is a draft again/],
  ])('%s: says the way that exists', async (code, text) => {
    const api = setup({ code, module: code, facts: {} });
    const { user } = open(api, 'en');
    await user.click(await screen.findByRole('button', { name: 'Resubmit' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Resubmit request' }));
    expect(dialog.getByText(text)).toBeInTheDocument();
    expect(dialog.queryByText(/cancel this request from its page/) !== null).toBe(code !== 'loan_change');
  });

  it('a new built-in type nobody described here: read only, without a promise', async () => {
    const api = setup({ code: 'brand_new', module: 'brand', facts: {} });
    const { user } = open(api, 'en');
    await user.click(await screen.findByRole('button', { name: 'Resubmit' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Resubmit request' }));
    expect(dialog.getByText(/come from the record itself/)).toBeInTheDocument();
    expect(dialog.queryByText(/cancel this request/)).toBeNull();
  });

  it('a type its requester may not cancel: sends him to HR', async () => {
    const api = setup({ mayCancel: false });
    const { user } = open(api, 'en');
    await user.click(await screen.findByRole('button', { name: 'Resubmit' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Resubmit request' }));
    expect(dialog.getByText(/ask HR to cancel this request/)).toBeInTheDocument();
    expect(dialog.queryByText(/cancel this request from its page/)).toBeNull();
  });

  it('a type that could not be read: nothing to edit until it is, and a retry brings the editor', async () => {
    let broken = true;
    const api = setup({
      code: 'letters.salary',
      module: null,
      facts: { purpose: 'bank' },
      extra: [http.get('*/v1/approvals/request-types', () => (broken ? HttpResponse.error() : undefined))],
    });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: AS_IS }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/تعذّر تحميل نوع الطلب/)).toBeInTheDocument();
    broken = false;
    await user.click(dialog.getByRole('button', { name: 'حاول مرة أخرى' }));
    expect(await dialog.findByLabelText('القيمة')).toHaveValue('bank');
  });

  it('my requests: "edit" only where something can be edited', async () => {
    const api = setup();
    renderScreen(
      <SessionProvider>
        <MyRequestsPage />
      </SessionProvider>,
      { client: api.client },
    );
    await waitFor(() => expect(screen.getByRole('button', { name: /^إعادة إرسال الطلب/ })).toBeInTheDocument());
    expect(screen.queryByRole('button', { name: /تعديل وإعادة إرسال/ })).toBeNull();
  });

  it('reads "built-in" from the module the server names', () => {
    expect(factsSource({ module: 'loans' }, false)).toBe('record');
    expect(factsSource({ module: 'loans' }, true)).toBe('record');
    expect(factsSource({ module: null }, false)).toBe('requester');
    expect(factsSource({ module: null }, true)).toBe('answers');
    expect(factsSource(undefined, false, true)).toBe('loading');
    expect(factsSource(undefined, false)).toBe('unknown');
  });
});
