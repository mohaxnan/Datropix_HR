import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { overviewOf } from '@/mocks/employeeOverviewMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { type EmployeeOverview, mergeOverview, splitGaps } from './overviewModel';

// The first page of a person's file (T-0210).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);
const TOP = employeeId(0);
const PERSON = employeeId(1);

/** Opens a file; `change` makes the server's answer number `call` (1, 2, …). Null = no answer. */
function open(
  id: string,
  { change, permissions = HR, locale = 'ar' }: { change?: (page: EmployeeOverview, call: number) => EmployeeOverview | null; permissions?: typeof HR; locale?: 'ar' | 'en' } = {},
) {
  const db = createPeopleDb({ count: 8 });
  let calls = 0;
  const answer = http.get('*/v1/people/employees/:id/overview', ({ params }) => {
    calls += 1;
    const page = overviewOf(db, db.employees.find((person) => person.id === params.id)!);
    const changed = change ? change(page, calls) : page;
    return changed ? HttpResponse.json(changed) : HttpResponse.error();
  });
  const client = createMockApiClient([answer, ...createPeopleHandlers(db)]);
  return { db, calls: () => calls, ...renderScreen(<EmployeeProfilePage id={id} />, { client, permissions, locale }) };
}

const part = (name: string) => within(screen.getByRole('region', { name }));
/** Two calls follow each other: a busy machine needs more than the usual second. */
const loaded = (name: string) => screen.findByRole('region', { name }, { timeout: 10_000 });
const TITLES = ['أين هو اليوم؟', 'وظيفته ومديره', 'ما ينقص ملفه', 'ما ينتهي قريبًا', 'طلبات عنه لم تُغلق', 'مهام تخصه لم تُنجز'];

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the first page of a file', () => {
  it('opens on where he is, his job, what is missing and what ends; each with the way there', async () => {
    const { user, db } = open(PERSON);
    await loaded(TITLES[0]!);
    const today = part('أين هو اليوم؟');
    expect(today.getByText('في إجازة')).toBeInTheDocument();
    expect(today.getByRole('link', { name: 'حضوره هذا الشهر' })).toHaveAttribute('href', `/time/attendance?employee=${PERSON}&month=${db.today.slice(0, 7)}`);
    const job = part('وظيفته ومديره');
    expect(job.getByRole('link', { name: 'أحمد المثالي' })).toHaveAttribute('href', `/people/employees/${TOP}`);
    const missing = part('ما ينقص ملفه');
    expect(missing.getAllByRole('listitem').map((item) => item.textContent)).toEqual(['جهة اتصال للطوارئأضف جهة اتصال للطوارئ', 'العنوان الوطنيأضف العنوان الوطني']);
    const ending = part('ما ينتهي قريبًا');
    expect(ending.getByText('بعد 12 يومًا')).toBeInTheDocument();
    expect(part('طلبات عنه لم تُغلق').getByText('لا طلبات مفتوحة.')).toBeInTheDocument();

    await user.click(ending.getByRole('button', { name: 'افتح الهوية الوطنية' }));
    expect(await screen.findByRole('tab', { name: 'الوثائق', selected: true })).toHaveFocus();
    await user.click(screen.getByRole('tab', { name: 'ملخص الملف' }));
    await user.click(await screen.findByRole('button', { name: 'أضف جهة اتصال للطوارئ' }));
    expect(screen.getByRole('tab', { name: 'البيانات الشخصية', selected: true })).toBeInTheDocument();
  });

  it('what is kept in the main form leads to the form; who may not write is offered nothing to add', async () => {
    const change = (page: EmployeeOverview): EmployeeOverview => ({ ...page, missing: { ...page.missing, items: ['IBAN', 'CONTRACT', 'MANAGER_INACTIVE'] } });
    const { unmount } = open(PERSON, { change });
    expect(await screen.findByRole('link', { name: 'أضف الآيبان' })).toHaveAttribute('href', `/people/employees/${PERSON}/edit`);
    expect(screen.getByText(/انتهت خدمة مديره الحالي/)).toBeInTheDocument();
    unmount();
    open(PERSON, { change, permissions: READER });
    expect(await screen.findByText('الآيبان')).toBeInTheDocument();
    expect(screen.queryByText('أضف', { exact: false, selector: 'a, button' })).toBeNull();
  });

  it('no manager is a hint for whoever stands at the top, not a gap', async () => {
    const { user } = open(TOP);
    await loaded('ما ينقص ملفه');
    const missing = part('ما ينقص ملفه');
    expect(missing.getByText('كل البيانات الأساسية مسجّلة.')).toBeInTheDocument();
    expect(missing.getByText(/هذا طبيعي لمن هو في أعلى الشركة/)).toBeInTheDocument();
    expect(missing.queryByRole('listitem')).toBeNull();
    await user.click(missing.getByRole('button', { name: 'حدّد مديرًا' }));
    expect(screen.getByRole('tab', { name: 'الوظيفة ومكان العمل', selected: true })).toBeInTheDocument();
  });

  it('a closed part says that it is closed and nothing more', async () => {
    const closed = 'CLOSED' as const;
    open(PERSON, {
      change: (page) => ({
        ...page,
        today: {
          status: null,
          attendance: { state: closed, check_in: null, check_out: null, shift_start: null, shift_end: null },
          leave: { state: closed, current: null, next: null },
        },
        missing: { state: 'OPEN', items: [], personal: closed },
        requests: { state: closed, items: [], more: false },
        tasks: { state: closed, items: [], more: false },
      }),
    });
    await loaded(TITLES[0]!);
    expect(part('أين هو اليوم؟').getByText('الحضور: مغلق أمامك.')).toBeInTheDocument();
    expect(part('أين هو اليوم؟').getByText(/لا نعرف أين هو اليوم/)).toBeInTheDocument();
    expect(part('ما ينقص ملفه').getByText('جهة الطوارئ والعنوان الوطني: مغلق أمامك.')).toBeInTheDocument();
    for (const name of ['طلبات عنه لم تُغلق', 'مهام تخصه لم تُنجز']) {
      expect(part(name).getByText(`${name}: مغلق أمامك.`)).toBeInTheDocument();
      expect(part(name).queryByText(/لا طلبات|لا مهام/)).toBeNull();
      expect(part(name).queryByRole('button')).toBeNull();
    }
  });

  it('a failed part is tried again while the rest stays, also when the next try fails or breaks another part', async () => {
    const failed = { state: 'FAILED' as const, items: [], more: false };
    const { user, calls } = open(PERSON, {
      change: (page, call) => {
        if (call === 1) return { ...page, tasks: failed };
        if (call === 2) return null;
        return { ...page, ending: { ...page.ending, state: 'FAILED', items: [] } };
      },
    });
    const again = await screen.findByRole('button', { name: 'أعد المحاولة مهام تخصه لم تُنجز' });
    expect(screen.getByText('بعد 12 يومًا')).toBeInTheDocument();
    await user.click(again);
    expect(await screen.findByText(/تعذّر تحميله مرة أخرى/)).toBeInTheDocument();
    expect(again).toHaveFocus();
    await user.click(again);
    expect(await part('مهام تخصه لم تُنجز').findByText('لا مهام مفتوحة.')).toBeInTheDocument();
    expect(calls()).toBe(3);
    // This try could not load what ends soon: what was shown before stays.
    expect(screen.getByText('بعد 12 يومًا')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('region', { name: 'مهام تخصه لم تُنجز' })).toHaveFocus());
  });

  it('open requests and tasks: for whom they wait, what is late, that there are more', async () => {
    const { db } = open(PERSON, {
      change: (page) => ({
        ...page,
        requests: {
          state: 'OPEN',
          more: true,
          items: [
            { id: 'r1', request_type_code: 'LOAN', type_name_ar: 'طلب سلفة', type_name_en: 'Loan request', returned: false, submitted_at: '2026-12-01T07:00:00Z', overdue: true, waits_for: null, waits_for_role_code: 'hr_admin' },
            { id: 'r2', request_type_code: 'LETTER', type_name_ar: 'طلب خطاب', type_name_en: 'Letter request', returned: true, submitted_at: '2026-12-02T07:00:00Z', overdue: false, waits_for: null, waits_for_role_code: null },
          ],
        },
        tasks: {
          state: 'OPEN',
          more: false,
          items: [
            { id: 't1', number: 'T-7', title: 'تجديد الإقامة', title_key: null, state: 'OPEN', due_on: addDays(page.as_of, -3), overdue_days: 3, assignee: page.job.manager },
            { id: 't2', number: 'T-8', title: 'تسليم الجهاز', title_key: null, state: 'OPEN', due_on: null, overdue_days: null, assignee: null },
          ],
        },
      }),
    });
    await loaded(TITLES[4]!);
    const requests = part('طلبات عنه لم تُغلق');
    expect(requests.getByRole('link', { name: 'طلب سلفة' })).toHaveAttribute('href', '/requests/r1');
    expect(requests.getByText(/^بانتظار: /)).toBeInTheDocument();
    expect(requests.queryByText(/hr_admin/)).toBeNull();
    expect(requests.getByText('تأخر الرد')).toBeInTheDocument();
    expect(requests.getByText('أُعيد إلى من قدّمه للتصحيح')).toBeInTheDocument();
    expect(requests.getByText(/ويوجد غيرها/)).toBeInTheDocument();
    const tasks = part('مهام تخصه لم تُنجز');
    expect(tasks.getByRole('link', { name: 'تجديد الإقامة' })).toHaveAttribute('href', '/tasks/t1');
    expect(tasks.getByText('متأخرة 3 أيام')).toBeInTheDocument();
    expect(tasks.getByText(`عند: ${db.employees[0]!.full_name_ar}`)).toBeInTheDocument();
    expect(tasks.getByText('لم يتسلّمها أحد بعد')).toBeInTheDocument();
  });

  it('somebody who has left: no attendance to read, nobody to move', async () => {
    open(employeeId(5), { locale: 'en' });
    await screen.findByText('Not employed today');
    const today = within(screen.getByRole('region', { name: 'Where is this person today?' }));
    expect(today.queryByText('No check-in today.')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Add Work location' })).toBeNull();
  });
});

describe('the parts of the page', () => {
  const db = createPeopleDb({ count: 2 });
  const page = overviewOf(db, db.employees[1]!);

  it('keeps what was there when a later try fails, and takes everything else', () => {
    const later: EmployeeOverview = {
      ...page,
      hire_date: '2021-01-01',
      today: { ...page.today, status: null, leave: { state: 'FAILED', current: null, next: null } },
      missing: { state: 'CLOSED', items: [], personal: 'CLOSED' },
      tasks: { state: 'FAILED', items: [], more: false },
    };
    const merged = mergeOverview(page, later);
    expect(merged).toMatchObject({ hire_date: '2021-01-01', today: { status: 'ON_LEAVE' }, tasks: { state: 'OPEN' } });
    // A right that was taken away meanwhile is not a failure: the part closes.
    expect(merged.missing.state).toBe('CLOSED');
  });

  it('takes the manager out of the gaps', () => {
    expect(splitGaps(['IBAN', 'MANAGER'])).toEqual({ gaps: ['IBAN'], noManager: true });
    expect(splitGaps(['MANAGER_INACTIVE'])).toEqual({ gaps: ['MANAGER_INACTIVE'], noManager: false });
  });
});

describe('a private leave on the first page (T-0247)', () => {
  it.each([
    ['ar', 'أين هو اليوم؟', 'إجازته القادمة: إجازة'],
    ['en', 'Where is this person today?', 'Next leave: Leave'],
  ] as const)('the next leave reads as the plain word, never the code (%s)', async (locale, title, line) => {
    open(PERSON, { locale });
    const today = await loaded(title);
    await waitFor(() => expect(today.textContent).toContain(line));
    expect(today.textContent).not.toMatch(/private/i);
  });
});
