import { addDays, todayCivilDate } from '@datropix/date-utils';
import { adminResources } from '@datropix/i18n/admin';
import { leaveResources } from '@datropix/i18n/leave';
import { rolesResources } from '@datropix/i18n/roles';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, startWindow } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { setting } from '@/test/adminFixtures';
import { renderScreen } from '@/test/fakeApi';
import { TypeVersionDialog } from './LeaveTypeDialogs';
import { MyLeavePage } from './MyLeavePage';
import { RequestLeaveDialog } from './RequestLeaveDialog';
import { EMPTY_LEAVE_FORM, refusalMessage, toLeaveRequestInput, toTypeVersionInput, typeToVersionValues } from './leaveModel';
import { emptyCompanyType, toCreateInput, validateCompanyType } from './leaveTypesModel';
import {
  OUTSIDE_WINDOW_PERMISSION,
  companyWindowOf,
  startWindowOf,
  windowMiss,
  windowReasonError,
  windowReasonRefusal,
  windowRuleError,
  windowRuleOf,
  windowRuleValue,
  windowSentence,
} from './requestWindowModel';

/** The date window of a leave request (T-0254 S1): the company setting, a type's own value, HR passing it with a reason. */

vi.setConfig({ testTimeout: 30_000 });

// The screen counts from the real (Saudi) today, so the mock does too.
const TODAY = todayCivilDate();

function mockApi(company: { past: number; future: number }, { outsideWindow = true, settingsReadable = true } = {}) {
  const people = createPeopleDb({ count: 6 });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, today: TODAY, me: people.employees[4]!.id });
  db.requestWindow = company;
  db.outsideWindow = outsideWindow;
  const settings = http.get('*/v1/tenancy/settings', () =>
    settingsReadable
      ? HttpResponse.json({
          settings: [
            setting('leave.request_max_past_days', 'LEAVE', 'INTEGER', company.past, -1),
            setting('leave.request_max_future_days', 'LEAVE', 'INTEGER', company.future, -1),
          ],
        })
      : HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'no', request_id: null, details: [] } }, { status: 403 }),
  );
  const client = createMockApiClient([settings, ...createPeopleHandlers(people), ...createLeaveHandlers(db)]);
  return { client, db, target: people.employees[4]! };
}

const HR_WITH_RIGHT = grantedPermissions([PERMISSION.leaveSubmitOnBehalf, OUTSIDE_WINDOW_PERMISSION, PERMISSION.settingsRead]);
const HR_WITHOUT_RIGHT = grantedPermissions([PERMISSION.leaveSubmitOnBehalf, PERMISSION.settingsRead]);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('the request window rules', () => {
  it('a type value replaces the company value; -1 is no limit; the caller own dates come from the server', () => {
    const company = { past: 5, future: 30 };
    expect(startWindowOf({ request_max_past_days: null, request_max_future_days: null }, company, '2027-01-10')).toEqual({
      earliest: '2027-01-05',
      latest: '2027-02-09',
    });
    expect(startWindowOf({ request_max_past_days: -1, request_max_future_days: 0 }, company, '2027-01-10')).toEqual({
      earliest: null,
      latest: '2027-01-10',
    });
    // The company is not readable: a side that follows it is unknown, one the type sets is known.
    expect(startWindowOf({ request_max_past_days: 2, request_max_future_days: null }, null, '2027-01-10')).toEqual({
      earliest: '2027-01-08',
      latest: undefined,
    });
    expect(startWindowOf({ earliest_start_date: null, latest_start_date: '2027-03-01' }, company, '2027-01-10')).toEqual({
      earliest: null,
      latest: '2027-03-01',
    });
    expect(companyWindowOf([{ key: 'leave.request_max_past_days', value: 3 }])).toBeNull();
  });

  it('a start outside misses on its side; the sentence says only what is known', () => {
    const range = { earliest: '2027-01-05', latest: '2027-02-09' };
    expect(windowMiss('2027-01-05', range)).toBeNull();
    expect(windowMiss('2027-01-04', range)).toBe('BEFORE');
    expect(windowMiss('2027-02-10', range)).toBe('AFTER');
    expect(windowMiss(null, range)).toBeNull();
    expect(windowSentence(range)).toEqual({ form: 'between', from: '2027-01-05', to: '2027-02-09' });
    expect(windowSentence({ earliest: '2027-01-05', latest: null })).toEqual({ form: 'from', from: '2027-01-05' });
    expect(windowSentence({ earliest: null, latest: null })).toBeNull();
    expect(windowSentence({ earliest: '2027-01-05', latest: undefined })).toBeNull();
    expect(refusalMessage('start_date', 'leave:error.BEFORE_REQUEST_WINDOW', undefined, true, range)).toEqual({
      key: 'leave:error.REQUEST_WINDOW_between',
      from: '2027-01-05',
      to: '2027-02-09',
    });
    expect(refusalMessage('start_date', 'leave:error.AFTER_REQUEST_WINDOW', undefined, true, { earliest: undefined, latest: null })).toEqual({
      key: 'leave:error.AFTER_REQUEST_WINDOW',
    });
  });

  it('the reason: required, at most 500 characters, sent only when given', () => {
    expect(windowReasonError('  ')).toBe('leave:form.required');
    expect(windowReasonError('x'.repeat(500))).toBeNull();
    expect(windowReasonError('x'.repeat(501))).toBe('leave:window.reasonTooLong');
    expect(windowReasonRefusal([{ field: 'outside_window_reason', code: 'TOO_LONG' }])).toBe('leave:window.reasonTooLong');
    expect(windowReasonRefusal([{ field: 'note', code: 'TOO_LONG' }])).toBeNull();
    const values = { ...EMPTY_LEAVE_FORM, leave_type_code: 'UNPAID', start_date: '2027-01-01', end_date: '2027-01-01' };
    expect(toLeaveRequestInput(values, 'e1', [], 'NONE', ' late paper ')).toMatchObject({ outside_window_reason: 'late paper' });
    expect(toLeaveRequestInput(values, 'e1', [], 'NONE', null)).not.toHaveProperty('outside_window_reason');
  });

  it('a type keeps its own values across versions; company / none / days map to null / -1 / n', () => {
    expect(windowRuleOf(null)).toEqual({ mode: 'COMPANY', days: '' });
    expect(windowRuleOf(-1)).toEqual({ mode: 'NONE', days: '' });
    expect(windowRuleOf(0)).toEqual({ mode: 'DAYS', days: '0' });
    expect(windowRuleValue({ mode: 'DAYS', days: '١٤' })).toBe(14);
    expect(windowRuleError({ mode: 'DAYS', days: '3651' })).toBe('leave:window.daysRange');
    expect(windowRuleError({ mode: 'DAYS', days: '' })).toBe('leave:form.required');
    expect(windowRuleError({ mode: 'NONE', days: 'x' })).toBeNull();
    const { db } = mockApi({ past: -1, future: -1 });
    const unpaid = { ...db.types.find((type) => type.code === 'UNPAID')!, request_max_past_days: 7, request_max_future_days: -1 };
    expect(toTypeVersionInput(typeToVersionValues(unpaid, TODAY))).toMatchObject({ request_max_past_days: 7, request_max_future_days: -1 });
    const created = { ...emptyCompanyType(TODAY), name_ar: 'س', name_en: 'X', code: 'co_x' };
    expect(toCreateInput(created, null)).toMatchObject({ request_max_past_days: null, request_max_future_days: null });
    expect(validateCompanyType({ ...created, request_max_future_days: { mode: 'DAYS', days: '-3' } }).request_max_future_days).toBe('leave:window.daysRange');
  });

  it('the mock answers like the server: the window of the type, the company one, no limit', () => {
    const { db } = mockApi({ past: 0, future: 30 });
    const unpaid = db.types.find((type) => type.code === 'UNPAID')!;
    expect(startWindow(db, unpaid)).toEqual({ earliest: TODAY, latest: addDays(TODAY, 30) });
    expect(startWindow(db, { ...unpaid, request_max_past_days: -1, request_max_future_days: 2 })).toEqual({ earliest: null, latest: addDays(TODAY, 2) });
  });
});

describe('the request form and the window', () => {
  it('the employee sees the allowed dates, the picker is bounded, and a start before them is refused with the dates', async () => {
    const { client, db } = mockApi({ past: 0, future: 30 });
    const before = db.requests.length;
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave' }));
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'UNPAID');
    const from = dialog.getByLabelText(/^From/);
    expect(from).toHaveAttribute('min', TODAY);
    expect(from).toHaveAttribute('max', addDays(TODAY, 30));
    expect(dialog.getByText(/The leave may start from .+ to .+\. \(by the type's rules in force today\)/)).toBeInTheDocument();
    await user.type(from, addDays(TODAY, -3));
    await user.type(dialog.getByLabelText(/^To/), addDays(TODAY, -3));
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText(/^This start date is not allowed: it must be from .+ to .+\.$/)).toBeInTheDocument();
    // No reason box for him, and nothing was sent.
    expect(dialog.queryByLabelText(/^Reason for starting outside/)).toBeNull();
    expect(db.requests).toHaveLength(before);
  });

  it('HR holding the right records a start outside with a reason, which the server keeps', async () => {
    const { client, db, target } = mockApi({ past: 5, future: 30 });
    const types = db.types.filter((type) => type.code === 'UNPAID');
    const onSubmitted = vi.fn();
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="Someone" onClose={() => {}} onSubmitted={onSubmitted} />,
      { client, locale: 'en', permissions: HR_WITH_RIGHT },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
    // The company setting is read for him: the dates are said, the picker stays open for a reason.
    expect(await dialog.findByText(/The leave may start from .+ to .+\./)).toBeInTheDocument();
    expect(dialog.getByLabelText(/^From/)).not.toHaveAttribute('min');
    const day = addDays(TODAY, -10);
    await user.type(dialog.getByLabelText(/^From/), day);
    await user.type(dialog.getByLabelText(/^To/), day);
    expect(dialog.getByText(/^The start date is outside the dates this type allows\. Your role lets you record it with a reason/)).toBeInTheDocument();
    const reason = dialog.getByLabelText(/^Reason for starting outside the allowed dates/);
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(reason).toHaveAttribute('aria-invalid', 'true'));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();

    await user.type(reason, 'The paper arrived late');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(onSubmitted).toHaveBeenCalled());
    const sent = db.requests.at(-1)!;
    expect(sent).toMatchObject({ employee_id: target.id, start_date: day });
    expect(db.windowReasons?.get(sent.id)).toBe('The paper arrived late');
  });

  it('HR without the right is refused on the form with the dates; a reason over 500 characters is said', async () => {
    const { client, db, target } = mockApi({ past: 5, future: 30 });
    const types = db.types.filter((type) => type.code === 'UNPAID');
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="Someone" onClose={() => {}} onSubmitted={() => {}} />,
      { client, locale: 'en', permissions: HR_WITHOUT_RIGHT },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
    await dialog.findByText(/The leave may start from/);
    const day = addDays(TODAY, 40);
    await user.type(dialog.getByLabelText(/^From/), day);
    await user.type(dialog.getByLabelText(/^To/), day);
    expect(dialog.queryByLabelText(/^Reason for starting outside/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText(/^This start date is not allowed: it must be from .+ to .+\.$/)).toBeInTheDocument();
  });

  it('when the form cannot know the window, the server asks for the reason and the box opens', async () => {
    const { client, db, target } = mockApi({ past: 5, future: 30 }, { settingsReadable: false });
    const types = db.types.filter((type) => type.code === 'UNPAID');
    const onSubmitted = vi.fn();
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="Someone" onClose={() => {}} onSubmitted={onSubmitted} />,
      { client, locale: 'en', permissions: grantedPermissions([PERMISSION.leaveSubmitOnBehalf, OUTSIDE_WINDOW_PERMISSION]) },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
    const day = addDays(TODAY, -10);
    await user.type(dialog.getByLabelText(/^From/), day);
    await user.type(dialog.getByLabelText(/^To/), day);
    expect(dialog.queryByText(/The leave may start/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    const reason = await dialog.findByLabelText(/^Reason for starting outside the allowed dates/);
    expect(reason).toHaveAttribute('aria-invalid', 'true');
    await user.type(reason, 'x'.repeat(501));
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText('The reason is longer than 500 characters.')).toBeInTheDocument();
    await user.clear(reason);
    await user.type(reason, 'Agreed with the manager');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(onSubmitted).toHaveBeenCalled());
  });

  it('the right not reaching this employee: the server refusal is said with the dates and the box closes (Arabic)', async () => {
    const { client, db, target } = mockApi({ past: 5, future: 30 }, { outsideWindow: false });
    const types = db.types.filter((type) => type.code === 'UNPAID');
    const { user } = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={target.id} employeeName="موظف" onClose={() => {}} onSubmitted={() => {}} />,
      { client, permissions: HR_WITH_RIGHT },
    );
    const dialog = within(await screen.findByRole('dialog', { name: 'طلب إجازة نيابة عن موظف' }));
    await dialog.findByText(/يمكن أن تبدأ الإجازة من/);
    const day = addDays(TODAY, -10);
    await user.type(dialog.getByLabelText(/^من تاريخ/), day);
    await user.type(dialog.getByLabelText(/^إلى تاريخ/), day);
    await user.type(dialog.getByLabelText(/^سبب البدء خارج التواريخ المسموحة/), 'سبب');
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await dialog.findByText(/^تاريخ البداية غير مسموح: يجب أن يكون من .+ إلى .+\.$/)).toBeInTheDocument();
    expect(dialog.queryByLabelText(/^سبب البدء خارج التواريخ المسموحة/)).toBeNull();
  });
});

describe('the type form and the window', () => {
  it('a new version starts from the type values, changes one side and sends both', async () => {
    const { client, db } = mockApi({ past: -1, future: -1 });
    db.types = db.types.map((type) => (type.code === 'UNPAID' ? { ...type, request_max_past_days: 7 } : type));
    const unpaid = db.types.find((type) => type.code === 'UNPAID')!;
    const onSaved = vi.fn();
    const { user } = renderScreen(<TypeVersionDialog type={unpaid} onClose={() => {}} onSaved={onSaved} />, { client, locale: 'en' });
    const dialog = within(await screen.findByRole('dialog', { name: 'New version of Unpaid leave' }));
    const group = within(dialog.getByRole('group', { name: 'Start date of a request' }));
    expect(group.getByLabelText('Earliest start (before the day of the request)')).toHaveValue('DAYS');
    expect(group.getByLabelText(/^Days before the day of the request/)).toHaveValue('7');
    const latest = group.getByLabelText('Latest start (after the day of the request)');
    expect(latest).toHaveValue('COMPANY');
    await user.selectOptions(latest, 'DAYS');
    const days = group.getByLabelText(/^Days after the day of the request/);
    await user.type(days, '4000');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await group.findByText('The number is a whole number from 0 to 3650.')).toBeInTheDocument();
    await user.clear(days);
    await user.type(days, '60');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(db.types.at(-1)).toMatchObject({ code: 'UNPAID', request_max_past_days: 7, request_max_future_days: 60 });
  });
});

describe('the request window in Arabic, and what is read with the start date (T-0116 u708)', () => {
  const dialogFor = async (api: ReturnType<typeof mockApi>, permissions = HR_WITH_RIGHT) => {
    const types = api.db.types.filter((type) => type.code === 'UNPAID');
    const view = renderScreen(
      <RequestLeaveDialog types={types} balances={[]} employeeId={api.target.id} employeeName="سارة" onClose={() => {}} onSubmitted={() => {}} />,
      { client: api.client, permissions },
    );
    return { ...view, dialog: within(await screen.findByRole('dialog', { name: 'طلب إجازة نيابة عن سارة' })) };
  };

  it('says the allowed dates and the note about today\'s rules in Arabic (u708-13)', async () => {
    const { dialog } = await dialogFor(mockApi({ past: 5, future: 30 }));
    expect(await dialog.findByText(/^يمكن أن تبدأ الإجازة من .+ إلى .+\. \(حسب قواعد النوع السارية اليوم\)$/)).toBeInTheDocument();
  });

  it('a start outside announces that a reason is now needed, and the note is read with the start date (u708-5, u708-13)', async () => {
    const { dialog, user } = await dialogFor(mockApi({ past: 5, future: 30 }));
    await dialog.findByText(/^يمكن أن تبدأ الإجازة من/);
    const from = dialog.getByLabelText(/^من تاريخ/);
    expect(dialog.queryByLabelText(/^سبب البدء خارج التواريخ المسموحة/)).toBeNull();
    await user.type(from, addDays(TODAY, -10));
    const note = await dialog.findByText('تاريخ البداية خارج التواريخ المسموحة لهذا النوع. يسمح لك دورك بتسجيله مع ذكر السبب، ويُحفظ السبب في سجل التدقيق.');
    // A live region that is always there tells a screen-reader user the form grew a required box.
    expect(note.closest('[role="status"]')).toHaveAttribute('aria-live', 'polite');
    expect(from.getAttribute('aria-describedby')!.split(' ')).toContain(note.id);
    const reason = dialog.getByLabelText(/^سبب البدء خارج التواريخ المسموحة/);
    expect(reason).toHaveAccessibleDescription('مطلوب، حتى 500 حرف.');
    // u708-6: the limit in the refusal is the same number as in the hint.
    await user.click(reason);
    await user.paste('س'.repeat(501));
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await dialog.findByText('السبب أطول من 500 حرف.')).toBeInTheDocument();
  });

  it('when the server asks for the reason, the box opens with a sentence that says why (u708-4)', async () => {
    const api = mockApi({ past: 5, future: 30 }, { settingsReadable: false });
    const { dialog, user } = await dialogFor(api, grantedPermissions([PERMISSION.leaveSubmitOnBehalf, OUTSIDE_WINDOW_PERMISSION]));
    const day = addDays(TODAY, -10);
    const from = dialog.getByLabelText(/^من تاريخ/);
    await user.type(from, day);
    await user.type(dialog.getByLabelText(/^إلى تاريخ/), day);
    expect(dialog.queryByLabelText(/^سبب البدء خارج التواريخ المسموحة/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await dialog.findByLabelText(/^سبب البدء خارج التواريخ المسموحة/)).toBeInTheDocument();
    const note = dialog.getByText('تاريخ البداية خارج التواريخ المسموحة لهذا النوع، فيلزم ذكر السبب، ويُحفظ في سجل التدقيق.');
    expect(from.getAttribute('aria-describedby')!.split(' ')).toContain(note.id);
  });

  it('the right has one name: the roles label, in the type form and in the settings (u708-8)', () => {
    for (const locale of ['ar', 'en'] as const) {
      const name = rolesResources[locale].perm.leave_request_outside_window;
      expect(adminResources[locale].hub.perm.leave_request_outside_window).toBe(name);
      expect(leaveResources[locale].window.type.hint).toContain(name);
    }
  });
});
