import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, companyLeaveType, createLeaveDb, createLeaveHandlers, defaultLeaveTypes } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import {
  EMPTY_LEAVE_FORM,
  articleNumber,
  eventKind,
  lawSource,
  eventRuleHints,
  isMaskedLeave,
  lawLineParts,
  myOfferedTypes,
  refusalMessage,
  serverFieldErrors,
  toLeaveRequestInput,
  validateLeaveForm,
} from './leaveModel';
import { MyLeavePage } from './MyLeavePage';
import { DAY_COUNT_DELAY_MS, RequestLeaveDialog } from './RequestLeaveDialog';
import type { LeaveRequest, LeaveType } from './leaveTypes';

vi.setConfig({ testTimeout: 30_000 });

const TODAY = '2027-01-10';
const byCode = (code: string) => [...defaultLeaveTypes(), companyLeaveType()].find((type) => type.code === code)!;

function mockApi(options: Parameters<typeof createLeaveDb>[0] = {}) {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, today: TODAY, withCompanyType: true, ...options });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db, people };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('request by type: rules (T-0248 S4)', () => {
  it('offers the employee only the types the server lists for her, with the rest of each type where known', () => {
    const list = [byCode('ANNUAL'), byCode('IDDAH')];
    const offered = myOfferedTypes([{ code: 'ANNUAL', name_ar: 'سنوية', name_en: 'Annual', event_rule: 'NONE', day_count: 'WORKING', law_ref: 'Art. 109' }], list);
    expect(offered.map((type) => type.code)).toEqual(['ANNUAL']);
    expect(offered[0]).toMatchObject({ balance_rule: 'ACCRUAL', name_en: 'Annual' });
    // A company type the listing does not show still comes with what the server said.
    expect(myOfferedTypes([{ code: 'co_x', name_ar: 'س', name_en: 'X', event_rule: 'OPTIONAL', day_count: 'CALENDAR', law_ref: null }], [])[0]).toMatchObject({
      code: 'co_x',
      event_rule: 'OPTIONAL',
    });
    // An older answer without the list: the enabled types, as before.
    expect(myOfferedTypes(undefined, list).map((type) => type.code)).toEqual(['ANNUAL', 'IDDAH']);
  });

  it('names the event date per type and says what the server checks with it', () => {
    expect(eventKind('bereavement_sibling')).toBe('death');
    expect(eventKind('iddah_short')).toBe('death');
    expect(eventKind('MATERNITY')).toBe('expectedBirth');
    expect(eventKind('paternity')).toBe('birth');
    expect(eventKind('newborn_care_unpaid')).toBe('birth');
    expect(eventKind('exam_unpaid')).toBe('exam');
    expect(eventKind('marriage')).toBe('marriage');
    expect(eventKind('co_training')).toBe('general');
    expect(eventRuleHints({ code: 'maternity', event_rule: 'REQUIRED' })).toEqual([{ key: 'request.event.rule.maternity' }]);
    expect(eventRuleHints({ code: 'iddah', event_rule: 'REQUIRED' })).toEqual([{ key: 'request.event.rule.onTheDay' }]);
    expect(eventRuleHints({ code: 'newborn_care', event_rule: 'REQUIRED' })).toEqual([{ key: 'request.event.rule.follows' }]);
    expect(eventRuleHints({ code: 'paternity', event_rule: 'REQUIRED', event_window_days: 7 })).toEqual([
      { key: 'request.event.rule.fromEvent' },
      { key: 'request.event.rule.window', n: 7 },
    ]);
    // u635-2 / u645-4: the two shapes the server sends, and any other text as it was sent.
    expect(lawSource('Art. 151(1)')).toEqual({ key: 'request.law.article', n: '151(1)' });
    // The server's annual leave names a range of articles.
    expect(lawSource('Arts. 109-111')).toEqual({ key: 'request.law.articles', n: '109', to: '111' });
    expect(lawSource('Annex 1 Art. 42')).toEqual({ key: 'request.law.regulation', annex: '1', n: '42' });
    expect(lawSource('Royal decree M/51')).toEqual({ key: 'request.law.statutory', ref: 'Royal decree M/51' });
    expect(eventRuleHints({ code: 'marriage', event_rule: 'OPTIONAL' })).toEqual([]);
  });

  it('builds the law line from what is known', () => {
    expect(articleNumber('Art. 151(1)')).toBe('151(1)');
    expect(articleNumber('Annex 1')).toBeNull();
    expect(lawLineParts(byCode('MATERNITY'))).toEqual([
      { key: 'request.law.statutory', ref: 'Art. 151(1)' },
      { key: 'request.law.upTo', days: 84 },
      { key: 'request.law.payFull' },
    ]);
    expect(lawLineParts(byCode('co_training'))).toEqual([
      { key: 'request.law.company' },
      { key: 'request.law.upTo', days: 10 },
      { key: 'request.law.perYear', days: 15 },
      { key: 'request.law.payFull' },
    ]);
    expect(lawLineParts(byCode('SICK')).at(-1)).toEqual({ key: 'request.law.payTiers' });
    expect(lawLineParts(byCode('UNPAID')).at(-1)).toEqual({ key: 'request.law.payNone' });
    // Only the source when the employee's list is all that is known.
    expect(lawLineParts({ law_ref: 'Art. 113' })).toEqual([{ key: 'request.law.statutory', ref: 'Art. 113' }]);
  });

  it('asks the event date only where the type has a rule, and sends it in Gregorian', () => {
    const values = { ...EMPTY_LEAVE_FORM, leave_type_code: 'MATERNITY', start_date: '2027-03-01', end_date: '2027-05-23' };
    expect(validateLeaveForm(values, 'REQUIRED').event_date).toBe('leave:form.required');
    expect(validateLeaveForm(values, 'OPTIONAL').event_date).toBeUndefined();
    expect(validateLeaveForm({ ...values, event_date: '2027-02-30' }, 'OPTIONAL').event_date).toBe('leave:form.dateInvalid');
    expect(validateLeaveForm({ ...values, event_date: '2027-02-30' }, 'NONE').event_date).toBeUndefined();
    const hijri = { ...values, calendar: 'HIJRI' as const, start_date: '1448-09-25', end_date: '1448-09-25', event_date: '1448-09-25' };
    expect(toLeaveRequestInput(hijri, null, [], 'REQUIRED').event_date).toMatch(/^2027-03-/);
    expect(toLeaveRequestInput({ ...values, event_date: '2027-03-20' }, null, [], 'NONE')).not.toHaveProperty('event_date');
  });

  it('says the server refusals in words, with the type numbers where it can', () => {
    expect(serverFieldErrors([{ field: 'event_date', code: 'REQUIRED' }], ['event_date'] as const)).toEqual({ event_date: 'leave:form.required' });
    expect(serverFieldErrors([{ field: 'start_date', code: 'TOO_EARLY' }], ['start_date'] as const)).toEqual({ start_date: 'leave:error.TOO_EARLY' });
    const training = byCode('co_training');
    expect(refusalMessage('end_date', 'leave:error.ABOVE_YEARLY_LIMIT', training, false)).toEqual({ key: 'leave:error.ABOVE_YEARLY_LIMIT_n', days: 15 });
    expect(refusalMessage('end_date', 'leave:error.ABOVE_YEARLY_LIMIT', undefined, false)).toEqual({ key: 'leave:error.ABOVE_YEARLY_LIMIT' });
    expect(refusalMessage('leave_type_code', 'leave:error.NOT_ELIGIBLE', training, true)).toEqual({ key: 'leave:error.NOT_ELIGIBLE_MINE' });
    expect(refusalMessage('leave_type_code', 'leave:error.NOT_ELIGIBLE', training, false)).toEqual({ key: 'leave:error.NOT_ELIGIBLE' });
    expect(refusalMessage('event_date', 'leave:error.OUT_OF_RANGE', training, false)).toEqual({ key: 'leave:error.EVENT_OUT_OF_RANGE' });
    expect(refusalMessage('end_date', 'leave:error.OUTSIDE_EVENT_WINDOW', { event_window_days: 7 }, false)).toEqual({
      key: 'leave:error.OUTSIDE_EVENT_WINDOW_n',
      days: 7,
    });
    expect(refusalMessage('start_date', 'leave:error.NOTICE_TOO_SHORT', { min_notice_days: 15 }, true)).toEqual({
      key: 'leave:error.NOTICE_TOO_SHORT_n',
      days: 15,
    });
  });

  it('treats a masked request as a type the reader may not see', () => {
    expect(isMaskedLeave({ leave_type_code: 'private' })).toBe(true);
    expect(isMaskedLeave({ leave_type_code: 'ANNUAL' })).toBe(false);
  });
});

describe('request dialog by type (T-0248 S4)', () => {
  it('an employee is offered her own types only, asks maternity with the expected birth, and sees the law refusal in words', async () => {
    // Employee 1 is a woman; the company type is closed to her by its audience.
    const me = employeeId(1);
    const { client, db } = mockApi({ me });
    db.types = db.types.map((type) => (type.code === 'co_training' ? { ...type, audience: { exclude: [me] } } : type));
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave' }));
    const select = dialog.getByLabelText(/^Leave type/);
    const offered = within(select)
      .getAllByRole('option')
      .map((option) => (option as HTMLOptionElement).value);
    expect(offered).toContain('MATERNITY');
    expect(offered).not.toContain('IDDAH'); // HR records it
    expect(offered).not.toContain('PATERNITY'); // for men
    expect(offered).not.toContain('co_training'); // not her audience

    await user.selectOptions(select, 'MATERNITY');
    expect(dialog.getByText('Labour law, Art. 151(1) · up to 84 days per request · full pay')).toBeInTheDocument();
    const event = dialog.getByLabelText(/^Date of birth, or the expected date/);
    await user.type(dialog.getByLabelText(/^From/), '2027-03-01');
    await user.type(dialog.getByLabelText(/^To/), '2027-05-23');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(event).toHaveAttribute('aria-invalid', 'true'));
    expect(db.requests.some((request) => request.leave_type_code === 'MATERNITY')).toBe(false);

    // Six weeks before the expected birth: the server's TOO_EARLY, said in words on the start date.
    await user.type(event, '2027-04-15');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText('Maternity leave starts at most four weeks before the expected birth.')).toBeInTheDocument();

    await user.clear(event);
    await user.type(event, '2027-03-20');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Your leave request was sent for approval.')).toBeInTheDocument();
    expect(db.requests.at(-1)).toMatchObject({ leave_type_code: 'MATERNITY', event_date: '2027-03-20', start_date: '2027-03-01', end_date: '2027-05-23' });
  });

  it('says the event date in Arabic for a death', async () => {
    const { client } = mockApi({ me: employeeId(1) });
    const { user } = renderScreen(<MyLeavePage />, { client });
    await user.click(await screen.findByRole('button', { name: 'طلب إجازة' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'طلب إجازة' }));
    await user.selectOptions(dialog.getByLabelText(/^نوع الإجازة/), 'BEREAVEMENT');
    expect(dialog.getByLabelText(/^تاريخ الوفاة/)).toBeInTheDocument();
    expect(dialog.getByText('نظام العمل، المادة 113 · حتى 5 أيام للطلب الواحد · بأجر كامل')).toBeInTheDocument();
  });

  it('HR on behalf: the yearly limit with its number, and the audience refusal', async () => {
    const { client, db } = mockApi();
    const target = db.employees[2]!;
    const seeded = db.requests[0]!;
    db.requests.push({
      ...seeded,
      id: '70000000-0000-4000-8000-0000000000aa',
      employee_id: target.id,
      leave_type_code: 'co_training',
      start_date: '2027-03-07',
      end_date: '2027-03-18',
      days: 10,
      status: 'APPROVED',
    } satisfies LeaveRequest);
    const types = db.types.filter((type) => type.code === 'co_training');
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="Someone" onClose={() => {}} onSubmitted={() => {}} />,
      { client, locale: 'en' },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
    await user.type(dialog.getByLabelText(/^From/), '2027-04-04');
    await user.type(dialog.getByLabelText(/^To/), '2027-04-11');
    await dialog.findByText('Days counted: 6', {}, { timeout: DAY_COUNT_DELAY_MS + 2000 });
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(
      await dialog.findByText('The days exceed the yearly limit of this type: 15 days a year, pending and approved requests together.'),
    ).toBeInTheDocument();

    db.types = db.types.map((type) => (type.code === 'co_training' ? { ...type, audience: { exclude: [target.id] } } : type));
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText('This type is not available for this employee.')).toBeInTheDocument();
  });

  it('HR on behalf of a private type outside its paper circle: one neutral sentence', async () => {
    const { client, db } = mockApi({ opensPapers: false });
    const target = db.employees[3]!; // a woman
    const types = db.types.filter((type) => type.code === 'IDDAH');
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="Someone" onClose={() => {}} onSubmitted={() => {}} />,
      { client, locale: 'en' },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
    expect(dialog.getByText(/^Only the employee and HR authorised for their papers/)).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Date of death/), '2027-02-07');
    await user.type(dialog.getByLabelText(/^From/), '2027-02-07');
    await user.type(dialog.getByLabelText(/^To/), '2027-02-20');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('You cannot record this type for this employee. HR authorised for their papers records it.');
    expect(db.requests.some((request) => request.leave_type_code === 'IDDAH')).toBe(false);
  });
});

describe('a new leave on days that a final settlement counted', () => {
  const refused = http.post('*/v1/leave/requests', () =>
    HttpResponse.json({ error: { code: 'CONFLICT', message: '', details: [{ field: 'settlement', code: 'SETTLED', message: '' }] } }, { status: 409 }),
  );
  it.each([
    [undefined, 'Your final settlement already covers these days, or the leave balance they come from. Please ask HR.'],
    [employeeId(2), /it has to be returned first\. If it is confirmed, the difference is settled by hand\.$/],
  ])('says it to the employee and to HR in their own words', async (target, words) => {
    const people = createPeopleDb({ count: 6 });
    const approvals = createApprovalsDb({ withRequests: false });
    const db = createLeaveDb({ employees: people.employees, approvals, today: TODAY });
    const client = createMockApiClient([refused, ...createLeaveHandlers(db)]);
    const { user } = renderScreen(
      <RequestLeaveDialog types={db.types.filter((type) => type.code === 'ANNUAL')} balances={[]} employeeId={target} employeeName={target && 'Someone'} onClose={() => {}} onSubmitted={() => {}} />,
      { client, locale: 'en' },
    );
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^From/), '2027-04-04');
    await user.type(dialog.getByLabelText(/^To/), '2027-04-08');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText(words)).toBeInTheDocument();
  });
});

describe('the request dialog: what is read with each field (T-0116)', () => {
  const open = async (types: LeaveType[], locale?: 'en') => {
    const { client } = mockApi();
    const view = renderScreen(<RequestLeaveDialog types={types} balances={[]} onClose={() => {}} onSubmitted={() => {}} />, { client, locale });
    const dialog = within(await screen.findByRole('dialog'));
    return { ...view, dialog };
  };

  it('the law line, the notice and the private note are described-by on the type field (u645-7)', async () => {
    const iddah = { ...byCode('IDDAH'), min_notice_days: 2 };
    const { dialog, user } = await open([byCode('ANNUAL'), iddah]);
    const select = dialog.getByLabelText(/^نوع الإجازة/);
    expect(select).not.toHaveAccessibleDescription();
    await user.selectOptions(select, 'IDDAH');
    const description = select.getAttribute('aria-describedby')!.split(' ').map((id) => document.getElementById(id)!.textContent).join(' ');
    expect(description).toContain('نظام العمل، المادة 160 · حتى 130 يومًا للطلب الواحد · بأجر كامل');
    // u645-2: the notice is not an order to a reader whose gender we do not know; «يومان» stands on its own.
    expect(description).toContain('أقل مهلة بين تقديم الطلب وبداية الإجازة: يومان.');
    expect(description).toContain('لا يرى نوع هذا الطلب إلا أنت والموارد البشرية المخوّلة');
  });

  it('a type from the implementing regulation names it in Arabic, never as the labour law in English (u645-4)', async () => {
    const dialysis = { ...byCode('UNPAID'), code: 'dialysis', law_ref: 'Annex 1 Art. 42', pay_bp: 10000 };
    const { dialog } = await open([dialysis]);
    expect(dialog.getByText('اللائحة التنفيذية لنظام العمل، الملحق 1، المادة 42 · بأجر كامل')).toBeInTheDocument();
    expect(dialog.queryByText(/Annex|Art\./)).toBeNull();
  });

  it('the event hint keeps the rules apart and counts the days with their plural form (u645-1, u645-6)', async () => {
    const { dialog, user } = await open([{ ...byCode('PATERNITY'), event_window_days: 7 }, { ...byCode('BEREAVEMENT'), event_window_days: 15 }]);
    await user.selectOptions(dialog.getByLabelText(/^نوع الإجازة/), 'PATERNITY');
    const birth = dialog.getByLabelText(/^تاريخ الولادة/);
    expect(birth).toHaveAccessibleDescription('تبدأ الإجازة في هذا التاريخ أو بعده. · وتقع كل أيامها في مدة طولها 7 أيام من هذا التاريخ.');
    await user.type(birth, '2027-02-12');
    expect(birth).toHaveAccessibleDescription(/^.*2027.* · تبدأ الإجازة في هذا التاريخ أو بعده\. · وتقع كل أيامها/);
    await user.selectOptions(dialog.getByLabelText(/^نوع الإجازة/), 'BEREAVEMENT');
    expect(dialog.getByLabelText(/^تاريخ الوفاة/)).toHaveAccessibleDescription(/في مدة طولها 15 يومًا من هذا التاريخ\.$/);
  });

  it('the intro does not speak of two dates (u880-4)', async () => {
    const { dialog } = await open([byCode('ANNUAL')]);
    expect(dialog.getByText('يُختار النوع والتاريخ؛ تُحسب الأيام حسب نوع الإجازة وأيام العطل.')).toBeInTheDocument();
  });

  it('My leave says so when no type can be asked for, where the button would be (u645-11)', async () => {
    const { client, db } = mockApi({ me: employeeId(1) });
    for (const type of db.types) type.enabled = false;
    renderScreen(<MyLeavePage />, { client });
    expect(await screen.findByRole('heading', { name: 'أرصدتي' })).toBeInTheDocument();
    expect(screen.getByText('لا توجد أنواع إجازة متاحة للطلب حاليًا؛ للاستفسار يُرجى التواصل مع الموارد البشرية.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'طلب إجازة' })).toBeNull();
  });
});
