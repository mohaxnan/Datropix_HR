import type { Schemas } from '@datropix/api-client';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { MOCK_WEEKLY_LIMIT_MINUTES, createScheduleDb, createScheduleHandlers } from '@/mocks/scheduleHandlers';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { RosterPage } from './RosterPage';
import { scheduleApi } from './scheduleApi';
import { ROSTER_FILTERS_KEY, rosterRange } from './scheduleModel';
import type { Roster, RosterAssignment, RosterConflict, ScheduleDay } from './scheduleTypes';

// Lazy-chunk screens with many calls: more than the defaults on a busy machine.
vi.setConfig({ testTimeout: 20_000 });
configure({ asyncUtilTimeout: 8_000 });

/** T-0262 S1: quick filters, grouping, day counters and the conflicts of the publish review. */

const TODAY = todayCivilDate();
const WEEK = rosterRange('week', TODAY);
const DATES = Array.from({ length: 7 }, (_, index) => addDays(WEEK.from, index));
const E1 = 'aaaaaaaa-0000-4000-8000-000000000001';
const E2 = 'aaaaaaaa-0000-4000-8000-000000000002';
const UNIT = '0a000000-0000-4000-8000-000000000101';
const PLACE = '0b000000-0000-4000-8000-000000000001';
const OFFICE_ID = 'bbbbbbbb-0000-4000-8000-000000000001';

function day(date: string, overrides: Partial<ScheduleDay> = {}): ScheduleDay {
  return {
    date,
    source: 'STANDING',
    assignment_id: null,
    temporary: false,
    shift_id: OFFICE_ID,
    pattern_name_ar: 'الدوام المكتبي (مثال)',
    pattern_name_en: 'Office day (sample)',
    color: 1,
    pattern_kind: 'FIXED',
    rest_day: false,
    periods: [],
    open_required_minutes: null,
    late_grace_minutes: 15,
    check_in_opens_before: 60,
    holiday: false,
    leave: false,
    leave_type_code: null,
    exempt: false,
    ramadan: false,
    note: null,
    draft: null,
    ...overrides,
  };
}

function roster(grouped: boolean): Roster {
  return {
    from: WEEK.from,
    to: WEEK.to,
    items: [
      { employee_id: E1, employee_code: 'E-001', full_name_ar: 'نورة (تجريبي)', full_name_en: 'Noura (sample)', org_unit_id: UNIT, work_location_id: PLACE, days: DATES.map((date) => day(date)) },
      {
        employee_id: E2,
        employee_code: 'E-002',
        full_name_ar: 'فهد (تجريبي)',
        full_name_en: 'Fahad (sample)',
        org_unit_id: null,
        work_location_id: null,
        days: DATES.map((date, index) => (index === 0 ? day(date, { source: 'NONE', shift_id: null }) : day(date))),
      },
    ],
    page: { has_more: false, next_cursor: null },
    draft_changes: 1,
    draft_employees: 1,
    day_counts: DATES.map((date, index) => ({ date, planned: index === 0 ? 1 : 2, off: 0, on_leave: 0, unassigned: index === 0 ? 1 : 0 })),
    groups: grouped
      ? [
          { id: UNIT, employees: 3 },
          { id: null, employees: 1 },
        ]
      : [],
  };
}

const DRAFT: RosterAssignment = {
  id: 'cccccccc-0000-4000-8000-000000000001',
  employee_id: E1,
  org_unit_id: null,
  kind: 'STANDING',
  status: 'DRAFT',
  shift_id: OFFICE_ID,
  rest_day: false,
  effective_from: DATES[2]!,
  effective_to: null,
  weekdays: null,
  note: null,
  change_reason: null,
  drafted_by_membership_id: null,
  published_by_membership_id: null,
  published_at: null,
  publish_batch_id: null,
  work_location_id: null,
};

const WEEKLY: RosterConflict = {
  employee_id: E1,
  date: DATES[0]!,
  code: 'WEEKLY_HOURS_OVER_LEGAL',
  blocking: true,
  law_article: 98,
  minutes: 3240,
  limit_minutes: 2880,
};
const SHORT_REST: RosterConflict = {
  employee_id: E2,
  date: DATES[3]!,
  code: 'SHORT_DAILY_REST',
  blocking: false,
  law_article: null,
  minutes: 600,
  limit_minutes: 720,
};

const blockedPreview = { changes: [DRAFT], employees: 1, warnings: [], conflicts: [WEEKLY, SHORT_REST], blocked: true };
const cleanPreview = { changes: [DRAFT], employees: 1, warnings: [], conflicts: [], blocked: false };

function rosterApi(extra: Record<string, Parameters<typeof fakeApi>[0][string]> = {}) {
  return fakeApi({
    'GET /v1/time/patterns': () => jsonResponse(200, { items: [] }),
    'GET /v1/time/roster': (request) => jsonResponse(200, roster(Boolean(request.query.get('group_by')))),
    'GET /v1/tenancy/legal-entities': () => jsonResponse(200, { items: [], page: { has_more: false, next_cursor: null } }),
    'GET /v1/people/org-units': () => jsonResponse(200, { items: [{ id: UNIT, name_ar: 'المستودع (مثال)', name_en: 'Warehouse (sample)' }] }),
    'GET /v1/people/work-locations': () =>
      jsonResponse(200, { items: [{ id: PLACE, name_ar: 'فرع الرياض (مثال)', name_en: 'Riyadh branch (sample)', status: 'ACTIVE' }] }),
    ...extra,
  });
}

const originalMatchMedia = window.matchMedia;
function setWide(wide: boolean) {
  window.matchMedia = (query: string) =>
    ({
      matches: wide,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList;
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  setWide(true);
});
afterEach(() => {
  window.matchMedia = originalMatchMedia;
  vi.restoreAllMocks();
});

const lastRosterQuery = (requests: ReturnType<typeof fakeApi>['requests']) => requests.filter((request) => request.path === '/v1/time/roster').at(-1)!.query;

describe('Roster quick filters, grouping and counters', () => {
  it('filters by work location and «unassigned», groups by unit with each group size, and remembers it', async () => {
    const { client, requests } = rosterApi();
    const { user } = renderScreen(<RosterPage />, { client });
    await screen.findByRole('grid');
    await user.selectOptions(await screen.findByLabelText('موقع العمل'), 'فرع الرياض (مثال)');
    await waitFor(() => expect(lastRosterQuery(requests).get('work_location_id')).toBe(PLACE));
    await user.click(screen.getByRole('checkbox', { name: 'من ليس له دوام فقط' }));
    await waitFor(() => expect(lastRosterQuery(requests).get('unassigned')).toBe('true'));
    await user.selectOptions(screen.getByLabelText('التجميع'), 'حسب الوحدة');
    await waitFor(() => expect(lastRosterQuery(requests).get('group_by')).toBe('ORG_UNIT'));
    const grid = await screen.findByRole('grid');
    expect(await within(grid).findByText('المستودع (مثال)، 3 موظفين')).toBeInTheDocument();
    expect(within(grid).getByText('بلا وحدة، موظف واحد')).toBeInTheDocument();
    expect(JSON.parse(window.localStorage.getItem(ROSTER_FILTERS_KEY)!)).toMatchObject({ work_location_id: PLACE, unassigned: true, group_by: 'ORG_UNIT' });

    await user.click(screen.getByRole('button', { name: 'مسح التصفية' }));
    await waitFor(() => expect(lastRosterQuery(requests).get('work_location_id')).toBeNull());
    expect(lastRosterQuery(requests).get('unassigned')).toBeNull();
    expect(lastRosterQuery(requests).get('group_by')).toBe('ORG_UNIT');
  });

  it('shows the counters of every day over the grid, and «no schedule» stands out', async () => {
    const { client } = rosterApi();
    renderScreen(<RosterPage />, { client });
    const grid = await screen.findByRole('grid');
    const lists = within(grid).getAllByRole('list', { name: /^عدد الموظفين يوم / });
    expect(lists).toHaveLength(7);
    expect(within(lists[0]!).getByText('بدوام: 1')).toBeInTheDocument();
    expect(within(lists[0]!).getByText('بلا دوام: 1')).toHaveClass('text-warning-fg');
    expect(within(lists[1]!).getByText('بدوام: 2')).toBeInTheDocument();
    expect(within(lists[1]!).getByText('إجازة: 0')).toBeInTheDocument();
    // Counters are header cells: the 14 schedule cells stay the only grid cells.
    expect(within(grid).getAllByRole('gridcell')).toHaveLength(14);
    expect(screen.getByText('الأعداد من الجدول المنشور (لا تشمل المسودة)، ولكل موظفي التصفية لا للصفحة المعروضة فقط.')).toBeInTheDocument();
  });

  it('shows the day counters and group headings on the phone list', async () => {
    setWide(false);
    window.localStorage.setItem(ROSTER_FILTERS_KEY, JSON.stringify({ group_by: 'WORK_LOCATION' }));
    const { client } = rosterApi({
      'GET /v1/time/roster': () => jsonResponse(200, { ...roster(false), groups: [{ id: PLACE, employees: 4 }, { id: null, employees: 1 }] }),
    });
    renderScreen(<RosterPage />, { client, locale: 'en' });
    const list = await screen.findByRole('region', { name: /^Schedule on / });
    expect(within(list).getByRole('list', { name: /^Employees on / })).toHaveTextContent(/Working: \d/);
    expect(within(list).getByRole('heading', { name: 'Riyadh branch (sample) · 4 employees' })).toBeInTheDocument();
    expect(within(list).getByRole('heading', { name: 'No work location · 1 employee' })).toBeInTheDocument();
  });
});

describe('Publish review with conflicts across days', () => {
  it('sends the work location and «unassigned» on export, discard, preview and publish, and says unit drafts stay out', async () => {
    window.localStorage.setItem(ROSTER_FILTERS_KEY, JSON.stringify({ work_location_id: PLACE, unassigned: true }));
    Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
    const { client, requests } = rosterApi({
      'GET /v1/time/roster/export': () => jsonResponse(200, { file_name: 'roster.csv', content_type: 'text/csv', content: 'x', row_count: 1 }),
      'POST /v1/time/roster/discard': () => jsonResponse(200, { discarded: 1 }),
      'POST /v1/time/roster/publish/preview': () => jsonResponse(200, cleanPreview),
      'POST /v1/time/roster/publish': () => jsonResponse(200, { batch_id: 'dddddddd-0000-4000-8000-000000000001', published: 1, notified: 1 }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    const filters = { work_location_id: PLACE, unassigned: true };

    await user.click(await screen.findByRole('button', { name: 'خيارات الجدول' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تصدير الجدول (CSV)' }));
    await screen.findByText('نُزّل الملف roster.csv.');
    const exported = requests.find((request) => request.path === '/v1/time/roster/export')!.query;
    expect(exported.get('work_location_id')).toBe(PLACE);
    expect(exported.get('unassigned')).toBe('true');

    await user.click(await screen.findByRole('button', { name: 'تجاهل المسودة' }));
    const discard = await screen.findByRole('dialog', { name: 'تجاهل المسودة؟' });
    expect(within(discard).getByRole('status')).toHaveTextContent('مع تصفية موقع العمل أو «من ليس له دوام فقط» تُحذف مسودات موظفي التصفية فقط، وتبقى مسودات تعيين الوحدة.');
    await user.click(within(discard).getByRole('button', { name: 'تجاهل المسودة' }));
    await waitFor(() => expect(requests.find((request) => request.path === '/v1/time/roster/discard')?.body).toMatchObject({ from: WEEK.from, to: WEEK.to, ...filters }));

    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const review = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    expect(await within(review).findByText('مع تصفية موقع العمل أو «من ليس له دوام فقط» تُنشر مسودات موظفي التصفية فقط، ولا تدخل مسودات تعيين الوحدة. أزل التصفية لنشرها.')).toBeInTheDocument();
    expect(requests.find((request) => request.path === '/v1/time/roster/publish/preview')!.body).toMatchObject(filters);
    await user.click(within(review).getByRole('button', { name: 'نشر تغيير واحد' }));
    await screen.findByText('نُشر تغيير واحد. أُشعر موظف واحد.');
    expect(requests.find((request) => request.path === '/v1/time/roster/publish')!.body).toMatchObject(filters);
  });

  it('without those filters sends neither and shows no note (the old scope)', async () => {
    const { client, requests } = rosterApi({ 'POST /v1/time/roster/publish/preview': () => jsonResponse(200, cleanPreview) });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'تجاهل المسودة' }));
    const discard = await screen.findByRole('dialog', { name: 'تجاهل المسودة؟' });
    expect(within(discard).queryByText(/^مع تصفية موقع العمل/)).toBeNull();
    await user.click(within(discard).getByRole('button', { name: 'إلغاء' }));
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const review = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    await within(review).findByRole('button', { name: 'نشر تغيير واحد' });
    expect(within(review).queryByText(/^مع تصفية موقع العمل/)).toBeNull();
    const body = requests.find((request) => request.path === '/v1/time/roster/publish/preview')!.body as Record<string, unknown>;
    expect(body.work_location_id ?? null).toBeNull();
    expect(body.unassigned ?? null).toBeNull();
  });

  it('says «no drafts for the people in this filter» when the filtered scope has none', async () => {
    window.localStorage.setItem(ROSTER_FILTERS_KEY, JSON.stringify({ work_location_id: PLACE }));
    const { client } = rosterApi({ 'POST /v1/time/roster/publish/preview': () => jsonResponse(200, { ...cleanPreview, changes: [], employees: 0 }) });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const review = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    expect(await within(review).findByText('لا توجد مسودات لموظفي التصفية في هذه الفترة.')).toBeInTheDocument();
    expect(within(review).queryByText('لا توجد تغييرات في المسودة لهذه الفترة.')).toBeNull();
    expect(within(review).getByText(/^مع تصفية موقع العمل/)).toBeInTheDocument();
  });

  it('with a search, publishes and discards only the people of the search result', async () => {
    const { client, requests } = rosterApi({
      'POST /v1/time/roster/discard': () => jsonResponse(200, { discarded: 1 }),
      'POST /v1/time/roster/publish/preview': () => jsonResponse(200, cleanPreview),
      'POST /v1/time/roster/publish': () => jsonResponse(200, { batch_id: 'dddddddd-0000-4000-8000-000000000001', published: 1, notified: 1 }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.type(await screen.findByRole('searchbox', { name: 'بحث عن موظف' }), 'نورة');
    await waitFor(() => expect(lastRosterQuery(requests).get('q')).toBe('نورة'));

    await user.click(await screen.findByRole('button', { name: 'تجاهل المسودة' }));
    const discard = await screen.findByRole('dialog', { name: 'تجاهل المسودة؟' });
    expect(within(discard).getByText('مع البحث عن موظف تُحذف مسودات من في نتيجة البحث فقط، وتبقى مسودات تعيين الوحدة.')).toBeInTheDocument();
    await user.click(within(discard).getByRole('button', { name: 'تجاهل المسودة' }));
    await waitFor(() => expect(requests.find((request) => request.path === '/v1/time/roster/discard')?.body).toMatchObject({ employee_ids: [E1, E2] }));

    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const review = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    expect(await within(review).findByText('مع البحث عن موظف تُنشر مسودات من في نتيجة البحث فقط، ولا تدخل مسودات تعيين الوحدة.')).toBeInTheDocument();
    expect(requests.find((request) => request.path === '/v1/time/roster/publish/preview')!.body).toMatchObject({ employee_ids: [E1, E2] });
    await user.click(within(review).getByRole('button', { name: 'نشر تغيير واحد' }));
    await screen.findByText('نُشر تغيير واحد. أُشعر موظف واحد.');
    expect(requests.find((request) => request.path === '/v1/time/roster/publish')!.body).toMatchObject({ employee_ids: [E1, E2] });
  });

  it('with a search whose result is not all shown, neither publishes nor discards until it is', async () => {
    const { client, requests } = rosterApi({
      'GET /v1/time/roster': (request) =>
        jsonResponse(200, { ...roster(false), page: request.query.get('q') ? { has_more: true, next_cursor: '2' } : { has_more: false, next_cursor: null } }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.type(await screen.findByRole('searchbox', { name: 'بحث عن موظف' }), 'فهد');
    await waitFor(() => expect(lastRosterQuery(requests).get('q')).toBe('فهد'));
    expect(await screen.findByText('لنشر مسودات نتيجة البحث أو تجاهلها اعرض النتيجة كاملة أولاً (حتى 500 موظف)، أو امسح البحث.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'مراجعة ونشر' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'تجاهل المسودة' })).toBeDisabled();
  });

  it('marks the legal conflict as blocking, keeps the warning apart, and publishes only with the recorded exception', async () => {
    const { client, requests } = rosterApi({
      'POST /v1/time/roster/publish/preview': () => jsonResponse(200, blockedPreview),
      'POST /v1/time/roster/publish': () => jsonResponse(200, { batch_id: 'dddddddd-0000-4000-8000-000000000001', published: 1, notified: 1 }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const dialog = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    const blocking = await within(dialog).findByRole('list', { name: 'تجاوز واحد للحد النظامي يمنع النشر' });
    expect(blocking).toHaveTextContent(/^يمنع النشر — نورة \(تجريبي\)، الأسبوع الذي يبدأ .+: ساعات العمل في الأسبوع 54 ساعة، والحد النظامي 48 ساعة \(المادة 98\)$/);
    const warnings = within(dialog).getByRole('list', { name: 'تحذير واحد عبر الأيام' });
    expect(warnings).toHaveTextContent(/^تحذير — فهد \(تجريبي\)، .+: الراحة بين دوامين 10 ساعات فقط، وهي أقل من 12 ساعة$/);

    const publish = within(dialog).getByRole('button', { name: 'نشر مع تسجيل الاستثناء' });
    expect(publish).toBeDisabled();
    expect(within(dialog).getByText('لا يُنشر حتى تؤكد الاستثناء وتكتب سببه، أو تعدّل المسودة.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('checkbox', { name: 'أؤكد أن لدى الشركة استثناءً نظامياً معتمداً يغطي التجاوزات المذكورة أعلاه' }));
    expect(publish).toBeDisabled();
    await user.type(within(dialog).getByLabelText(/^سبب الاستثناء/), '  موافقة مكتب العمل رقم 7  ');
    expect(within(dialog).getByText(/23 من 300 حرف/)).toBeInTheDocument();
    expect(publish).toBeEnabled();
    await user.click(publish);
    expect(await screen.findByText('نُشر تغيير واحد. أُشعر موظف واحد.')).toBeInTheDocument();
    const sent = requests.find((request) => request.path === '/v1/time/roster/publish')!;
    expect(sent.body).toMatchObject({ from: WEEK.from, to: WEEK.to, notify: true, accept_legal_conflicts: true, legal_exception_reason: 'موافقة مكتب العمل رقم 7' });
  });

  it('publishes a roster with warnings only, and never sends an exception', async () => {
    const { client, requests } = rosterApi({
      'POST /v1/time/roster/publish/preview': () => jsonResponse(200, { ...cleanPreview, conflicts: [SHORT_REST] }),
      'POST /v1/time/roster/publish': () => jsonResponse(200, { batch_id: 'dddddddd-0000-4000-8000-000000000001', published: 1, notified: 1 }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const dialog = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    expect(await within(dialog).findByRole('list', { name: 'تحذير واحد عبر الأيام' })).toBeInTheDocument();
    expect(within(dialog).queryByRole('checkbox', { name: /^أؤكد أن لدى الشركة استثناء/ })).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'نشر تغيير واحد' }));
    await screen.findByText('نُشر تغيير واحد. أُشعر موظف واحد.');
    const sent = requests.find((request) => request.path === '/v1/time/roster/publish')!;
    expect(sent.body).not.toHaveProperty('accept_legal_conflicts');
    expect(sent.body).not.toHaveProperty('legal_exception_reason');
  });

  it('says who and which rule when the publish is refused with 409, then shows the switch from the new review', async () => {
    const { client } = rosterApi({
      'POST /v1/time/roster/publish/preview': (_, index) => jsonResponse(200, index === 0 ? cleanPreview : blockedPreview),
      'POST /v1/time/roster/publish': () => errorResponse(409, 'CONFLICT', [{ field: E1, code: `WEEKLY_HOURS_OVER_LEGAL_${DATES[0]!.replaceAll('-', '')}` }]),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const dialog = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    await user.click(await within(dialog).findByRole('button', { name: 'نشر تغيير واحد' }));
    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('لم يُنشر شيء: تغيّرت المسودة بعد فتح المراجعة، وصار فيها تجاوز للحد النظامي.');
    expect(alert).toHaveTextContent(/نورة \(تجريبي\)، .+: ساعات العمل في الأسبوع فوق الحد النظامي/);
    expect(await within(dialog).findByRole('checkbox', { name: /^أؤكد أن لدى الشركة استثناءً نظامياً معتمداً/ })).toBeInTheDocument();
  });

  it('puts the server refusal of the reason under the reason field', async () => {
    const { client } = rosterApi({
      'POST /v1/time/roster/publish/preview': () => jsonResponse(200, blockedPreview),
      'POST /v1/time/roster/publish': () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'legal_exception_reason', code: 'TOO_LONG' }]),
    });
    const { user } = renderScreen(<RosterPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Review and publish' }));
    const dialog = await screen.findByRole('dialog', { name: /^Review and publish roster/ });
    expect(await within(dialog).findByText('1 case over a legal limit blocks publishing', { selector: 'p' })).toBeInTheDocument();
    expect(within(dialog).getByRole('list', { name: '1 case over a legal limit blocks publishing' })).toHaveTextContent('(Art. 98)');
    await user.click(within(dialog).getByRole('checkbox', { name: /^I confirm the company holds an approved legal exception/ }));
    await user.type(within(dialog).getByLabelText(/^Reason for the exception/), 'Approval 7');
    await user.click(within(dialog).getByRole('button', { name: 'Publish and record the exception' }));
    expect(await within(dialog).findByText('The reason is longer than 300 characters.')).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Reason for the exception/)).toHaveAttribute('aria-invalid', 'true');
  });
});

describe('Roster mock answers like the server (T-0262 S1)', () => {
  function mock() {
    const people = createPeopleDb({ count: 6, today: TODAY });
    const db = createScheduleDb({ people, today: TODAY });
    return { db, people, client: createMockApiClient(createScheduleHandlers(db)) };
  }

  it('counts each employee once a day, groups in row order and filters by work location', async () => {
    const { client, people } = mock();
    const grouped = await scheduleApi.roster(client, { from: WEEK.from, to: WEEK.to, group_by: 'WORK_LOCATION' });
    const data = grouped.data!;
    expect(data.day_counts).toHaveLength(7);
    for (const count of data.day_counts) expect(count.planned + count.off + count.on_leave + count.unassigned).toBe(data.items.length);
    expect(data.groups.reduce((sum, group) => sum + group.employees, 0)).toBe(data.items.length);
    expect(data.groups.map((group) => group.id)).toEqual([...new Set(data.items.map((row) => row.work_location_id))]);
    const place = [...people.job.places.values()].find((id): id is string => id !== null)!;
    const filtered = (await scheduleApi.roster(client, { from: WEEK.from, to: WEEK.to, work_location_id: place })).data!;
    expect(filtered.items.length).toBeGreaterThan(0);
    expect(filtered.items.every((row) => row.work_location_id === place)).toBe(true);
  });

  it('scopes preview, discard and export to the view filters; a unit-wide draft is left out only when filtered', async () => {
    const { client, db, people } = mock();
    const inDb = new Set(db.employees.map((employee) => employee.id));
    const [employeeId, place] = [...people.job.places.entries()].find(([id, at]) => at !== null && inDb.has(id))! as [string, string];
    const from = addDays(TODAY, 2);
    const to = addDays(TODAY, 8);
    const base = db.assignments[0]!;
    const unitDraft: RosterAssignment = { ...base, id: 'cccccccc-0000-4000-8000-0000000000f1', employee_id: null, org_unit_id: people.orgUnits[0]!.id, status: 'DRAFT', effective_from: from };
    const ownDraft: RosterAssignment = { ...base, id: 'cccccccc-0000-4000-8000-0000000000e1', employee_id: employeeId, kind: 'TEMPORARY', status: 'DRAFT', effective_from: from, effective_to: from };
    db.assignments.push(unitDraft, ownDraft);
    const ids = (preview: { changes: RosterAssignment[] }) => preview.changes.map((change) => change.id);

    // No filter: the old scope, unit drafts included.
    expect(ids((await scheduleApi.previewPublish(client, { from, to })).data!)).toEqual(expect.arrayContaining([unitDraft.id, ownDraft.id]));
    const atPlace = (await scheduleApi.previewPublish(client, { from, to, work_location_id: place })).data!;
    expect(ids(atPlace)).toContain(ownDraft.id);
    expect(ids(atPlace)).not.toContain(unitDraft.id);
    expect(atPlace.changes.every((change) => change.employee_id !== null && people.job.places.get(change.employee_id) === place)).toBe(true);
    expect(ids((await scheduleApi.previewPublish(client, { from, to, unassigned: true })).data!)).not.toContain(unitDraft.id);

    const shown = (await scheduleApi.roster(client, { from, to, work_location_id: place })).data!.items.length;
    const exported = (await scheduleApi.exportRoster(client, { from, to, work_location_id: place })).data!;
    expect(exported.row_count).toBe(shown);
    expect(shown).toBeLessThan(db.employees.length);

    const discarded = (await scheduleApi.discardDrafts(client, { from, to, work_location_id: place })).data!;
    expect(discarded.discarded).toBe(atPlace.changes.length);
    expect(db.assignments.some((assignment) => assignment.id === unitDraft.id)).toBe(true);
    expect(db.assignments.some((assignment) => assignment.id === ownDraft.id)).toBe(false);
  });

  it('blocks a 54-hour week with 409 naming each conflict, refuses a bad exception, and records a good one', async () => {
    const { client, db } = mock();
    const draft = db.assignments.find((assignment) => assignment.status === 'DRAFT' && assignment.shift_id === db.patterns[4]!.id)!;
    const scope: Schemas['RosterScopeInput'] = { from: addDays(TODAY, 2), to: addDays(TODAY, 15), employee_ids: [draft.employee_id!] };
    const preview = (await scheduleApi.previewPublish(client, scope)).data!;
    expect(preview.blocked).toBe(true);
    // The range holds at least one whole week of the six 9-hour days.
    const weekly = preview.conflicts.find((conflict) => conflict.code === 'WEEKLY_HOURS_OVER_LEGAL' && conflict.minutes === 54 * 60)!;
    expect(weekly).toMatchObject({ blocking: true, law_article: 98, limit_minutes: MOCK_WEEKLY_LIMIT_MINUTES });

    const refused = await scheduleApi.publish(client, scope);
    expect(refused.response.status).toBe(409);
    expect((refused.error as Schemas['ErrorResponse']).error.details).toContainEqual({ field: draft.employee_id, code: `WEEKLY_HOURS_OVER_LEGAL_${weekly.date.replaceAll('-', '')}` });
    expect(draft.status).toBe('DRAFT');

    const noReason = await scheduleApi.publish(client, { ...scope, accept_legal_conflicts: true });
    expect((noReason.error as Schemas['ErrorResponse']).error.details).toEqual([{ field: 'legal_exception_reason', code: 'REQUIRED' }]);
    const noSwitch = await scheduleApi.publish(client, { ...scope, legal_exception_reason: 'موافقة' });
    expect((noSwitch.error as Schemas['ErrorResponse']).error.details).toEqual([{ field: 'legal_exception_reason', code: 'ONLY_WITH_ACCEPT' }]);

    const done = await scheduleApi.publish(client, { ...scope, accept_legal_conflicts: true, legal_exception_reason: ' موافقة 7 ' });
    expect(done.data?.published).toBe(1);
    expect(draft.status).toBe('PUBLISHED');
    expect(db.exceptions).toHaveLength(1);
    expect(db.exceptions[0]!.reason).toBe('موافقة 7');
  });
});
