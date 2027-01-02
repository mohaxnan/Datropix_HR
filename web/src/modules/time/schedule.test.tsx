import { addDays, todayCivilDate } from '@datropix/date-utils';
import { configure, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MySchedulePage } from '@/modules/me/MySchedulePage';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { PatternEditorRoutePage } from './PatternEditorPage';
import { PatternsPage } from './PatternsPage';
import { RosterPage } from './RosterPage';
import { rosterRange } from './scheduleModel';
import type { Roster, RosterAssignment, ScheduleDay, WorkPattern } from './scheduleTypes';
import { SpecialCasesPage } from './SpecialCasesPage';
import { DayStatusBadge, NoDeductionNote } from './timeUi';

// Lazy-chunk screens with many calls: more than the defaults on a busy machine.
vi.setConfig({ testTimeout: 20_000 });
configure({ asyncUtilTimeout: 8_000 });

const TODAY = todayCivilDate();
const TOMORROW = addDays(TODAY, 1);
const E1 = 'aaaaaaaa-0000-4000-8000-000000000001';
const E2 = 'aaaaaaaa-0000-4000-8000-000000000002';
const OFFICE_ID = 'bbbbbbbb-0000-4000-8000-000000000001';
const SPLIT_ID = 'bbbbbbbb-0000-4000-8000-000000000002';
const FLEX_ID = 'bbbbbbbb-0000-4000-8000-000000000003';
const ALL = [
  PERMISSION.timeShiftManage,
  PERMISSION.timeRosterRead,
  PERMISSION.timeRosterAssign,
  PERMISSION.timeRosterPublish,
  PERMISSION.timeExemptionManage,
  PERMISSION.timeAttendanceRead,
  // HR reads the company list (T-0141: without it the directory asks GET /v1/people/team instead).
  PERMISSION.employeeRead,
];

function pattern(overrides: Partial<WorkPattern>): WorkPattern {
  return {
    id: OFFICE_ID,
    code: 'OFFICE',
    name_ar: 'الدوام المكتبي (مثال)',
    name_en: 'Office day (sample)',
    kind: 'FIXED',
    color: 1,
    note: null,
    is_default: false,
    active: true,
    work_days: [1, 2, 3, 4, 7],
    periods: [1, 2, 3, 4, 7].map((weekday) => ({ weekday, seq: 1, start_time: '08:00', end_time: '17:00', ends_next_day: false, unpaid_break_minutes: 60 })),
    ramadan_periods: [],
    has_ramadan_times: false,
    late_grace_minutes: 15,
    early_leave_grace_minutes: 0,
    late_counts_from: 'PERIOD_START',
    check_in_opens_before: 60,
    check_in_closes_after: 240,
    check_out_closes_after: 240,
    missing_out_rule: 'INCOMPLETE',
    open_mode: null,
    open_required_minutes: null,
    open_earliest: null,
    open_latest: null,
    ot_mode: 'AFTER_END',
    ot_min_minutes: 30,
    ot_needs_assignment: true,
    daily_cap_minutes: 600,
    applies_from: null,
    people_count: 0,
    warnings: [],
    ...overrides,
  };
}

const OFFICE = pattern({ is_default: true, people_count: 124 });
const SPLIT = pattern({
  id: SPLIT_ID,
  code: 'SPLIT',
  name_ar: 'دوام الفترتين (مثال)',
  name_en: 'Split day (sample)',
  color: 2,
  people_count: 6,
  periods: [1, 2, 3, 4, 7].flatMap((weekday) => [
    { weekday, seq: 1, start_time: '09:00', end_time: '13:00', ends_next_day: false, unpaid_break_minutes: 0 },
    { weekday, seq: 2, start_time: '17:00', end_time: '22:00', ends_next_day: false, unpaid_break_minutes: 0 },
  ]),
  warnings: [{ code: 'SPAN_OVER_12', weekday: 7 }],
});
const FLEX = pattern({
  id: FLEX_ID,
  code: 'FLEX',
  name_ar: 'ساعات مرنة (مثال)',
  name_en: 'Flexible hours (sample)',
  kind: 'OPEN',
  color: 4,
  periods: [],
  open_mode: 'DAILY',
  open_required_minutes: 480,
  ot_mode: 'AFTER_TARGET',
  people_count: 9,
});

function day(date: string, overrides: Partial<ScheduleDay> = {}): ScheduleDay {
  return {
    date,
    source: 'STANDING',
    assignment_id: null,
    temporary: false,
    shift_id: OFFICE_ID,
    pattern_name_ar: OFFICE.name_ar,
    pattern_name_en: OFFICE.name_en,
    color: 1,
    pattern_kind: 'FIXED',
    rest_day: false,
    periods: [{ weekday: 7, seq: 1, start_time: '08:00', end_time: '17:00', ends_next_day: false, unpaid_break_minutes: 60 }],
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

const WEEK = rosterRange('week', TODAY);
const DATES = Array.from({ length: 7 }, (_, index) => addDays(WEEK.from, index));
const DRAFT_DATE = DATES[4]!;

function roster(): Roster {
  return {
    from: WEEK.from,
    to: WEEK.to,
    items: [
      {
        employee_id: E1,
        employee_code: 'E-001',
        full_name_ar: 'نورة (تجريبي)',
        full_name_en: 'Noura (sample)',
        org_unit_id: null,
        work_location_id: null,
        days: DATES.map((date) =>
          date === DRAFT_DATE ? day(date, { draft: { assignment_id: 'cccccccc-0000-4000-8000-000000000001', kind: 'TEMPORARY', shift_id: SPLIT_ID, rest_day: false } }) : day(date),
        ),
      },
      {
        employee_id: E2,
        employee_code: 'E-002',
        full_name_ar: 'فهد (تجريبي)',
        full_name_en: 'Fahad (sample)',
        org_unit_id: null,
        work_location_id: null,
        days: DATES.map((date, index) => (index === 1 ? day(date, { leave: true }) : index === 5 ? day(date, { rest_day: true }) : day(date))),
      },
    ],
    page: { has_more: false, next_cursor: null },
    draft_changes: 1,
    draft_employees: 1,
    day_counts: [],
    groups: [],
  };
}

const DRAFT_CHANGE: RosterAssignment = {
  id: 'cccccccc-0000-4000-8000-000000000001',
  employee_id: E1,
  org_unit_id: null,
  kind: 'TEMPORARY',
  status: 'DRAFT',
  shift_id: SPLIT_ID,
  rest_day: false,
  effective_from: DRAFT_DATE,
  effective_to: DRAFT_DATE,
  weekdays: null,
  note: 'جرد (مثال)',
  change_reason: null,
  drafted_by_membership_id: null,
  published_by_membership_id: null,
  published_at: null,
  publish_batch_id: null,
  work_location_id: null,
};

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
});
afterEach(() => {
  window.matchMedia = originalMatchMedia;
});

describe('Work patterns list', () => {
  it('lists patterns in Arabic with kind, hours, default, people and warnings', async () => {
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [OFFICE, SPLIT, FLEX] }) });
    renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL) });
    expect(await screen.findByRole('heading', { level: 1, name: 'أنماط الدوام' })).toBeInTheDocument();
    const list = await screen.findByRole('region', { name: 'أنماط دوام الشركة' });
    const office = within(list).getByRole('listitem', { name: 'الدوام المكتبي (مثال)' });
    expect(within(office).getByText('الافتراضي')).toBeInTheDocument();
    expect(within(office).getByText('124 موظفاً')).toBeInTheDocument();
    expect(within(office).getByText('8:00 ص – 5:00 م')).toBeInTheDocument();
    expect(within(office).getByText('أحد، إثنين، ثلاثاء، أربعاء، خميس')).toBeInTheDocument();
    const split = within(list).getByRole('listitem', { name: 'دوام الفترتين (مثال)' });
    expect(within(split).getByText('9:00 ص – 1:00 م')).toBeInTheDocument();
    expect(within(split).getByText('5:00 م – 10:00 م')).toBeInTheDocument();
    expect(within(split).getByText('تحذير واحد')).toBeInTheDocument();
    const flex = within(list).getByRole('listitem', { name: 'ساعات مرنة (مثال)' });
    expect(within(flex).getByText('مفتوح')).toBeInTheDocument();
    expect(within(flex).getByText('8 ساعات يومياً · أحد، إثنين، ثلاثاء، أربعاء، خميس')).toBeInTheDocument();
  });

  it('shows how long a day is, the flexible start and when each punch counts', async () => {
    const night = pattern({
      id: SPLIT_ID,
      name_en: 'Night (sample)',
      periods: [7, 1].map((weekday) => ({ weekday, seq: 1, start_time: '18:00', end_time: '02:00', ends_next_day: true, unpaid_break_minutes: 30 })),
      work_days: [7, 1],
      flexible_start_minutes: 15,
      check_in_opens_before: 120,
      check_in_closes_after: 120,
      check_out_opens_before: 120,
      check_out_closes_after: 120,
    });
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [night, SPLIT, FLEX] }) });
    renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    const row = within(await screen.findByRole('listitem', { name: 'Night (sample)' }));
    for (const text of ['6:00 PM – 2:00 AM', 'Next day', '7.5 hours', 'plus a 30 min break', '15 min', 'From 4:00 PM', 'Until 8:15 PM', 'From 12:00 AM (next day)', 'Until 4:15 AM (next day)']) {
      expect(row.getByText(text)).toBeInTheDocument();
    }
    // Two periods a day: no single clock time is right, so the minutes are said.
    const split = within(screen.getByRole('listitem', { name: 'Split day (sample)' }));
    expect(split.getByText('60 min before the start')).toBeInTheDocument();
    expect(split.getByText('No earliest time')).toBeInTheDocument();
  });

  it('counts the flexible start in the minutes too, when the days differ', async () => {
    const differing = pattern({
      periods: [
        { weekday: 7, seq: 1, start_time: '08:00', end_time: '16:00', ends_next_day: false, unpaid_break_minutes: 0 },
        { weekday: 1, seq: 1, start_time: '09:00', end_time: '15:00', ends_next_day: false, unpaid_break_minutes: 0 },
      ],
      work_days: [7, 1],
      flexible_start_minutes: 60,
      check_in_closes_after: 240,
      check_out_closes_after: 240,
    });
    // 8 hours, 60 and 690 minutes after: past the 20 hours the server counts from the start.
    const long = { ...differing, id: SPLIT_ID, name_en: 'Long (sample)', check_out_closes_after: 690 };
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [differing, long] }) });
    renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    const row = within(await screen.findByRole('listitem', { name: 'Office day (sample)' }));
    expect(row.getByText('Until 300 min after the start')).toBeInTheDocument();
    expect(row.getByText('Until 300 min after the end')).toBeInTheDocument();
    const cut = within(screen.getByRole('listitem', { name: 'Long (sample)' }));
    expect(cut.getByText('Until 750 min after the end, and no more than 20 hours after the start')).toBeInTheDocument();
  });

  it.each([
    [null, true],
    [180, false],
  ])('before making a pattern with the check-in end %s the default, says 240 minutes will be saved: %s', async (check_in_closes_after, said) => {
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [pattern({ check_in_closes_after })] }) });
    const { user } = renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    await user.click(within(await screen.findByRole('listitem', { name: 'Office day (sample)' })).getByRole('button'));
    await user.click(await screen.findByRole('menuitem', { name: /default/i }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.queryAllByText(/240 minutes will be saved/)).toHaveLength(said ? 1 : 0);
  });

  it('with a flexible start, says how late a check-in still counts: 240 minutes and the flexible ones', async () => {
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [pattern({ check_in_closes_after: null, flexible_start_minutes: 60 })] }) });
    const { user } = renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    await user.click(within(await screen.findByRole('listitem', { name: 'Office day (sample)' })).getByRole('button'));
    await user.click(await screen.findByRole('menuitem', { name: /default/i }));
    expect(within(await screen.findByRole('dialog')).getByText(/240 minutes will be saved.*more than 300 minutes after the start will not count/)).toBeInTheDocument();
  });

  it('making a pattern the default keeps its flexible start and its check-out opening', async () => {
    const flexible = pattern({ flexible_start_minutes: 90, check_out_opens_before: 45 });
    const { client, requests } = fakeApi({
      'GET /v1/time/patterns': () => jsonResponse(200, { items: [flexible] }),
      [`PUT /v1/time/patterns/${OFFICE_ID}`]: () => jsonResponse(200, flexible),
    });
    const { user } = renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    await user.click(within(await screen.findByRole('listitem', { name: 'Office day (sample)' })).getByRole('button'));
    await user.click(await screen.findByRole('menuitem', { name: /default/i }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Make default' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PUT')).toBe(true));
    expect(requests.find((request) => request.method === 'PUT')!.body).toMatchObject({ is_default: true, flexible_start_minutes: 90, check_out_opens_before: 45 });
  });

  it('explains why a pattern in use cannot be turned off and links to its roster', async () => {
    const { client, requests } = fakeApi({
      'GET /v1/time/patterns': () => jsonResponse(200, { items: [OFFICE, SPLIT] }),
      [`POST /v1/time/patterns/${SPLIT_ID}/deactivate`]: () => errorResponse(409, 'CONFLICT', [{ field: 'people_count', code: 'IN_USE' }]),
    });
    const { user } = renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL) });
    await user.click(await screen.findByRole('button', { name: 'إجراءات دوام الفترتين (مثال)' }));
    await user.click(await screen.findByRole('menuitem', { name: 'إيقاف' }));
    const confirm = await screen.findByRole('dialog', { name: 'إيقاف النمط؟' });
    await user.click(within(confirm).getByRole('button', { name: 'إيقاف' }));
    const blocked = await screen.findByRole('dialog', { name: 'إيقاف النمط؟' });
    expect(await within(blocked).findByText('لا يمكن إيقاف هذا النمط لأن عليه دواماً منشوراً لاحقاً لـ 6 موظفين. انقلهم إلى نمط آخر أولاً.')).toBeInTheDocument();
    expect(within(blocked).getByRole('link', { name: 'عرض جدول الدوام لهذا النمط' })).toHaveAttribute('href', `/time/roster?pattern=${SPLIT_ID}`);
    expect(requests.some((request) => request.path.endsWith('/deactivate'))).toBe(true);
  });

  it('shows the empty state with the new-pattern menu', async () => {
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [] }) });
    const { user } = renderScreen(<PatternsPage />, { client, permissions: grantedPermissions(ALL) });
    expect(await screen.findByText('لا توجد أنماط دوام بعد. أنشئ نمطاً لتحديد أوقات العمل.')).toBeInTheDocument();
    await user.click(screen.getAllByRole('button', { name: 'نمط جديد' })[0]!);
    expect(await screen.findByRole('menuitem', { name: 'ثابت (بأوقات محددة)' })).toHaveAttribute('href', '/admin/time/patterns/new?kind=FIXED');
    expect(screen.getByRole('menuitem', { name: 'مفتوح (ساعات فقط)' })).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: 'نسخ نمط قائم' })).toBeInTheDocument();
  });
});

describe('Pattern editor', () => {
  it('warns about a 13-hour span with its article while typing, still saves, and shows the server warning', async () => {
    window.history.replaceState(null, '', '/admin/time/patterns/new?kind=FIXED');
    const created = pattern({ id: SPLIT_ID, code: 'P-NEW', name_ar: 'حراسة (مثال)', name_en: 'Guard (sample)', warnings: [{ code: 'SPAN_OVER_12', weekday: 7 }] });
    const { client, requests } = fakeApi({
      'GET /v1/time/patterns': () => jsonResponse(200, { items: [OFFICE] }),
      'POST /v1/time/patterns': () => jsonResponse(201, created),
      [`GET /v1/time/patterns/${SPLIT_ID}`]: () => jsonResponse(200, created),
    });
    const { user } = renderScreen(<PatternEditorRoutePage />, { client, permissions: grantedPermissions(ALL) });
    expect(await screen.findByRole('heading', { level: 1, name: 'نمط ثابت جديد' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('راجع الحقول المعلّمة قبل الحفظ.')).toBeInTheDocument();
    expect(requests.some((request) => request.method === 'POST')).toBe(false);

    await user.type(screen.getByLabelText(/^الاسم بالعربية/), 'حراسة (مثال)');
    await user.type(screen.getByLabelText(/^الاسم بالإنجليزية/), 'Guard (sample)');
    fireEvent.change(screen.getByLabelText('بداية الفترة 1 يوم الأحد'), { target: { value: '07:00' } });
    fireEvent.change(screen.getByLabelText('نهاية الفترة 1 يوم الأحد'), { target: { value: '20:00' } });
    // Every other working day follows Sunday: one notice per day, with the article.
    expect(screen.getAllByText('المدة من أول الدوام إلى آخره في الأحد أكثر من 12 ساعة (المادة 101).').length).toBeGreaterThan(0);
    expect(screen.getAllByText('مجموع العمل: 12 ساعة').length).toBe(5);

    // Late and early-leave grace are separate fields.
    const early = screen.getByLabelText(/^سماحية الخروج المبكر/);
    fireEvent.change(early, { target: { value: '5' } });
    await user.click(screen.getByRole('button', { name: 'حفظ' }));

    await screen.findByText('حُفظ النمط.');
    const post = requests.find((request) => request.method === 'POST')!;
    expect(post.body).toMatchObject({ name_ar: 'حراسة (مثال)', kind: 'FIXED', late_grace_minutes: 15, early_leave_grace_minutes: 5, color: 2 });
    const periods = (post.body as { periods: Array<{ weekday: number; start_time: string; end_time: string }> }).periods;
    expect(periods).toHaveLength(5);
    expect(periods.every((period) => period.start_time === '07:00' && period.end_time === '20:00')).toBe(true);
    expect(await screen.findByText('حُفظ النمط مع هذه التنبيهات:')).toBeInTheDocument();
    expect(window.location.pathname).toBe(`/admin/time/patterns/${SPLIT_ID}`);
  });

  it('adds a second period, refuses overlaps, and splits a Sunday', async () => {
    window.history.replaceState(null, '', '/admin/time/patterns/new?kind=FIXED');
    const { client } = fakeApi({ 'GET /v1/time/patterns': () => jsonResponse(200, { items: [] }) });
    const { user } = renderScreen(<PatternEditorRoutePage />, { client, locale: 'en', permissions: grantedPermissions(ALL) });
    await user.click(await screen.findByRole('button', { name: 'Add a period to Sunday' }));
    fireEvent.change(screen.getByLabelText('Start of period 2 on Sunday'), { target: { value: '16:00' } });
    await user.type(screen.getByLabelText(/^Name in Arabic/), 'تجربة');
    await user.type(screen.getByLabelText(/^Name in English/), 'Trial');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Periods on Sunday overlap.')).toBeInTheDocument();
    // Monday follows Sunday until customized.
    expect(screen.getAllByText("Same hours as Sunday").length).toBe(4);
    await user.click(screen.getByRole('button', { name: "Customize Monday's hours" }));
    expect(screen.getAllByText('Same hours as Sunday').length).toBe(3);
    expect(screen.getByRole('button', { name: "Follow Sunday's hours" })).toBeInTheDocument();
  });

  it('asks from which date an edit of a used pattern applies, and sends it', async () => {
    window.history.replaceState(null, '', `/admin/time/patterns/${OFFICE_ID}`);
    const { client, requests } = fakeApi({
      [`GET /v1/time/patterns/${OFFICE_ID}`]: () => jsonResponse(200, OFFICE),
      [`PUT /v1/time/patterns/${OFFICE_ID}`]: (request) => jsonResponse(200, { ...OFFICE, applies_from: (request.body as { apply_from: string }).apply_from }),
    });
    const { user } = renderScreen(<PatternEditorRoutePage />, { client, permissions: grantedPermissions(ALL) });
    expect(await screen.findByRole('heading', { level: 1, name: 'تعديل «الدوام المكتبي (مثال)»' })).toBeInTheDocument();
    expect(screen.getByText('لا يتغير النوع بعد الحفظ؛ لتغييره انسخ النمط.')).toBeInTheDocument();
    const grace = screen.getByLabelText(/^سماحية التأخير/);
    fireEvent.change(grace, { target: { value: '10' } });
    await user.click(screen.getByRole('button', { name: 'حفظ' }));
    const dialog = await screen.findByRole('dialog', { name: 'تطبيق التعديل' });
    expect(within(dialog).getByText(/يطبَّق التعديل على 124 موظفاً ابتداءً من/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'حفظ التعديل' }));
    await screen.findByText('حُفظ النمط.');
    const put = requests.find((request) => request.method === 'PUT')!;
    expect(put.body).toMatchObject({ apply_from: TOMORROW, late_grace_minutes: 10 });
  });

  it('reads, checks and sends the flexible start and the check-out opening', async () => {
    window.history.replaceState(null, '', `/admin/time/patterns/${OFFICE_ID}`);
    const flexible = pattern({ flexible_start_minutes: 90, check_out_opens_before: 45 });
    const { client, requests } = fakeApi({
      [`GET /v1/time/patterns/${OFFICE_ID}`]: () => jsonResponse(200, flexible),
      [`PUT /v1/time/patterns/${OFFICE_ID}`]: () => jsonResponse(200, flexible),
    });
    const { user } = renderScreen(<PatternEditorRoutePage />, { client, permissions: grantedPermissions(ALL), locale: 'en' });
    const start = await screen.findByLabelText(/^Flexible start/);
    const opens = screen.getByLabelText(/^Check-out accepted from/);
    expect(start).toHaveValue(90);
    expect(opens).toHaveValue(45);
    await user.clear(start);
    await user.type(start, '400');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(screen.getByText('The value must be between 0 and 360.')).toBeInTheDocument();
    await user.clear(start);
    await user.type(start, '30');
    await user.clear(opens);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'PUT')).toBe(true));
    const { body } = requests.find((request) => request.method === 'PUT')!;
    expect(body).toMatchObject({ flexible_start_minutes: 30 });
    expect(body).not.toHaveProperty('check_out_opens_before');
  });

  it('gives an OPEN pattern hours, mode and days, and no grace section', async () => {
    window.history.replaceState(null, '', '/admin/time/patterns/new?kind=OPEN');
    const { client, requests } = fakeApi({
      'GET /v1/time/patterns': () => jsonResponse(200, { items: [] }),
      'POST /v1/time/patterns': () => jsonResponse(201, FLEX),
      [`GET /v1/time/patterns/${FLEX_ID}`]: () => jsonResponse(200, FLEX),
    });
    const { user } = renderScreen(<PatternEditorRoutePage />, { client, locale: 'en', permissions: grantedPermissions(ALL) });
    expect(await screen.findByRole('heading', { level: 1, name: 'New open pattern' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Grace and punch windows' })).toBeNull();
    await user.type(screen.getByLabelText(/^Name in Arabic/), 'مرن');
    await user.type(screen.getByLabelText(/^Name in English/), 'Flex');
    await user.click(screen.getByRole('radio', { name: 'Weekly hours' }));
    const hours = screen.getByLabelText(/^Required hours/);
    fireEvent.change(hours, { target: { value: '50' } });
    expect(screen.getByText('Weekly work is over 48 hours (Art. 98).')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(requests.some((request) => request.method === 'POST')).toBe(true));
    expect(requests.find((request) => request.method === 'POST')!.body).toMatchObject({ kind: 'OPEN', open_mode: 'WEEKLY', open_required_minutes: 3000, periods: null });
  });
});

function rosterApi(extra: Record<string, Parameters<typeof fakeApi>[0][string]> = {}) {
  return fakeApi({
    'GET /v1/time/patterns': () => jsonResponse(200, { items: [OFFICE, SPLIT, FLEX] }),
    'GET /v1/time/roster': () => jsonResponse(200, roster()),
    'GET /v1/tenancy/legal-entities': () => jsonResponse(200, { items: [], page: { has_more: false, next_cursor: null } }),
    'GET /v1/people/org-units': () => jsonResponse(200, { items: [] }),
    ...extra,
  });
}

describe('Roster (desktop grid)', () => {
  beforeEach(() => setWide(true));

  it('marks a draft in words, moves with arrows in RTL, and opens the cell menu with Enter', async () => {
    const { client, requests } = rosterApi();
    const { user } = renderScreen(<RosterPage />, { client });
    const grid = await screen.findByRole('grid');
    const cells = within(grid).getAllByRole('gridcell');
    expect(cells).toHaveLength(14);
    const draftCell = cells[4]!;
    expect(draftCell).toHaveAccessibleName(/في المسودة: مؤقت: دوام الفترتين \(مثال\)$/);
    expect(within(draftCell).getByText('مسودة: مؤقت: دوام الفترتين (مثال)')).toBeInTheDocument();
    expect(within(cells[8]!).getByText('إجازة')).toBeInTheDocument();
    expect(within(cells[12]!).getByText('راحة')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'مسودة' })).toHaveTextContent('تغيير واحد في المسودة لـ موظف واحد');
    expect(requests.find((request) => request.path === '/v1/time/roster')!.query.get('include_drafts')).toBe('true');

    cells[0]!.focus();
    await user.keyboard('{ArrowLeft}');
    expect(cells[1]).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(cells[8]).toHaveFocus();
    await user.keyboard('{ArrowRight}');
    expect(cells[7]).toHaveFocus();
    await user.keyboard('{ArrowUp}{Enter}');
    const menu = await screen.findByRole('dialog', { name: /^نورة \(تجريبي\)، / });
    expect(within(menu).getByText(/^الدوام المنشور: الدوام المكتبي \(مثال\)/)).toBeInTheDocument();
    expect(within(menu).getByRole('link', { name: 'عرض الحضور' })).toHaveAttribute('href', expect.stringContaining(`/time/attendance?employee=${E1}`));
  });

  it('reviews the draft with warnings and their reason, then publishes without notifying', async () => {
    const { client, requests } = rosterApi({
      'POST /v1/time/roster/publish/preview': () =>
        jsonResponse(200, { changes: [DRAFT_CHANGE], employees: 1, warnings: [{ employee_id: E1, date: DRAFT_DATE, code: 'SPAN_OVER_12' }], conflicts: [], blocked: false }),
      'POST /v1/time/roster/publish': () => jsonResponse(200, { batch_id: 'dddddddd-0000-4000-8000-000000000001', published: 1, notified: 0 }),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'مراجعة ونشر' }));
    const dialog = await screen.findByRole('dialog', { name: /^مراجعة ونشر الجدول/ });
    expect(await within(dialog).findByText('تغيير واحد، موظف واحد')).toBeInTheDocument();
    expect(within(dialog).getByText('⚠ تحذير واحد')).toBeInTheDocument();
    expect(within(dialog).getByText(/^نورة \(تجريبي\)، .*: المدة من أول الدوام إلى آخره في .* أكثر من 12 ساعة \(المادة 101\)\.$/)).toBeInTheDocument();
    expect(within(dialog).getByText(/^نورة \(تجريبي\)، .*: دوام مؤقت «دوام الفترتين \(مثال\)»$/)).toBeInTheDocument();
    expect(within(dialog).getByText('ملاحظة: جرد (مثال)')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('checkbox', { name: 'إشعار الموظفين المتأثرين بالجدول الجديد' }));
    await user.click(within(dialog).getByRole('button', { name: 'نشر تغيير واحد' }));
    expect(await screen.findByText('نُشر تغيير واحد. لم يُرسل إشعار.')).toBeInTheDocument();
    const publish = requests.find((request) => request.path === '/v1/time/roster/publish')!;
    expect(publish.body).toMatchObject({ from: WEEK.from, to: WEEK.to, notify: false });
  });

  it('shows the overlap with the person and dates, and replaces it on request', async () => {
    let calls = 0;
    const { client, requests } = rosterApi({
      'POST /v1/time/roster/changes': () => {
        calls += 1;
        return calls === 1
          ? errorResponse(409, 'CONFLICT', [{ field: E1, code: `OVERLAP_${TOMORROW.replaceAll('-', '')}_${TOMORROW.replaceAll('-', '')}` }])
          : jsonResponse(201, { items: [DRAFT_CHANGE] });
      },
    });
    const { user } = renderScreen(<RosterPage />, { client });
    const grid = await screen.findByRole('grid');
    await user.click(within(grid).getByRole('checkbox', { name: 'تحديد أيام نورة (تجريبي)' }));
    await user.click(screen.getByRole('button', { name: 'تعيين دوام للمحدد (1)' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعيين دوام' });
    await user.click(within(dialog).getByRole('radio', { name: /^دوام مؤقت/ }));
    fireEvent.change(within(dialog).getByLabelText(/^من تاريخ/), { target: { value: TOMORROW } });
    fireEvent.change(within(dialog).getByLabelText(/^إلى تاريخ/), { target: { value: TOMORROW } });
    await user.selectOptions(within(dialog).getByLabelText(/^النمط/), 'دوام الفترتين (مثال)');
    await user.click(within(dialog).getByRole('button', { name: 'إضافة إلى المسودة' }));
    expect(await within(dialog).findByText(/^يتداخل مع دوام مؤقت قائم لـ نورة \(تجريبي\) \(/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'استبدال المتداخل' }));
    expect(await screen.findByText('أُضيف التغيير إلى المسودة. لا يُطبَّق حتى يُنشر.')).toBeInTheDocument();
    const posts = requests.filter((request) => request.path === '/v1/time/roster/changes');
    expect(posts[0]!.body).toMatchObject({ employee_ids: [E1], kind: 'TEMPORARY', shift_id: SPLIT_ID, from: TOMORROW, to: TOMORROW, replace_overlaps: null });
    expect(posts[1]!.body).toMatchObject({ replace_overlaps: true });
  });

  it('says in Arabic why a change in a locked payroll month is refused', async () => {
    const { client } = rosterApi({
      'POST /v1/time/roster/changes': () => errorResponse(409, 'CONFLICT', [{ field: 'from', code: 'PAYROLL_LOCKED' }]),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    const grid = await screen.findByRole('grid');
    const futureCell = within(grid).getAllByRole('gridcell')[6]!;
    await user.click(futureCell);
    const menu = await screen.findByRole('dialog', { name: /^نورة \(تجريبي\)، / });
    await user.click(within(menu).getByRole('button', { name: 'جعله يوم راحة' }));
    expect(await screen.findByText('شهر الرواتب لهذا اليوم مقفل، فلا يمكن تعديل دوامه.')).toBeInTheDocument();
  });

  it('says both ways out when the day is on a confirmed attendance sheet', async () => {
    const { client } = rosterApi({
      'POST /v1/time/roster/changes': () => errorResponse(409, 'CONFLICT', [{ field: 'from', code: 'SHEET_CONFIRMED' }]),
    });
    const { user } = renderScreen(<RosterPage />, { client });
    const grid = await screen.findByRole('grid');
    await user.click(within(grid).getAllByRole('gridcell')[6]!);
    const menu = await screen.findByRole('dialog', { name: /^نورة \(تجريبي\)، / });
    await user.click(within(menu).getByRole('button', { name: 'جعله يوم راحة' }));
    const message = await screen.findByText(/في هذا التغيير يوم من كشف حضور مؤكد/);
    expect(message).toHaveTextContent('إن لم يُرسل مسير ذلك الشهر فأعد فتح كشفه أولاً.');
    expect(message).toHaveTextContent('وإن أُرسل فلا يُفتح الكشف');
  });

  it('hides draft controls from a reader and asks only for the published roster', async () => {
    const { client, requests } = rosterApi();
    renderScreen(<RosterPage />, { client, permissions: grantedPermissions([PERMISSION.timeRosterRead]) });
    await screen.findByRole('grid');
    expect(screen.queryByRole('checkbox', { name: 'إظهار المسودة' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'مراجعة ونشر' })).toBeNull();
    expect(requests.find((request) => request.path === '/v1/time/roster')!.query.get('include_drafts')).toBe('false');
  });
});

describe('Roster (phone, 390 px)', () => {
  beforeEach(() => setWide(false));

  it('shows a day list under a date strip, and one person\'s week', async () => {
    const { client } = rosterApi();
    const { user } = renderScreen(<RosterPage />, { client, locale: 'en' });
    expect(await screen.findByRole('group', { name: 'Days of the week' })).toBeInTheDocument();
    expect(screen.queryByRole('grid')).toBeNull();
    await user.click(screen.getAllByRole('button', { name: new RegExp(`^Thursday `) })[0]!);
    const list = screen.getByRole('region', { name: /^Schedule on / });
    expect(within(list).getByText('Draft: Temporary: Split day (sample)')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Employee view' }));
    await user.selectOptions(screen.getByLabelText('Employee'), 'Fahad (sample) · E-002');
    const person = screen.getByRole('region', { name: "Fahad (sample)'s schedule" });
    expect(within(person).getByText('Leave')).toBeInTheDocument();
    expect(within(person).getByText('Rest')).toBeInTheDocument();
  });
});

describe('Special cases', () => {
  const EMPLOYEES = {
    items: [
      { id: E1, employee_code: 'E-001', full_name_ar: 'نورة (تجريبي)', full_name_en: 'Noura (sample)' },
      { id: E2, employee_code: 'E-002', full_name_ar: 'فهد (تجريبي)', full_name_en: 'Fahad (sample)' },
    ],
    page: { has_more: false, next_cursor: null },
  };

  it('lists cases with two status chips and needs one of the two flags to add', async () => {
    const { client, requests } = fakeApi({
      'GET /v1/people/employees': () => jsonResponse(200, EMPLOYEES),
      'GET /v1/time/employee-rules': () =>
        jsonResponse(200, {
          items: [{ id: 'eeeeeeee-0000-4000-8000-000000000001', employee_id: E1, punch_exempt: true, ramadan_reduced: false, effective_from: TODAY, effective_to: null, reason_code: 'SENIOR', reason_text: null }],
        }),
      'POST /v1/time/employee-rules': () => jsonResponse(201, {}),
    });
    const { user } = renderScreen(<SpecialCasesPage />, { client, permissions: grantedPermissions(ALL) });
    const row = await screen.findByRole('listitem', { name: 'نورة (تجريبي)' });
    expect(within(row).getByText('معفى من البصمة: نعم')).toBeInTheDocument();
    expect(within(row).getByText('تخفيض ساعات رمضان: لا')).toBeInTheDocument();
    expect(within(row).getByText('إدارة عليا')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'إضافة حالة' }));
    const dialog = await screen.findByRole('dialog', { name: 'حالة خاصة جديدة' });
    await user.selectOptions(within(dialog).getByLabelText(/^الموظف/), 'فهد (تجريبي) · E-002');
    await user.click(within(dialog).getByRole('checkbox', { name: 'معفى من البصمة' }));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText('اختر إعفاءً أو «تخفيض ساعات رمضان» أو كليهما.')).toBeInTheDocument();
    // A refused save moves the focus in the next frame: wait for it, so it never lands in the middle of the
    // next step (it used to jump to the first checkbox while the reason was being typed: random failures).
    await waitFor(() => expect(within(dialog).getByRole('checkbox', { name: 'معفى من البصمة' })).toHaveFocus());
    await user.click(within(dialog).getByRole('checkbox', { name: 'تخفيض ساعات رمضان' }));
    await user.selectOptions(within(dialog).getByLabelText(/^السبب/), 'أخرى');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText('اكتب التفاصيل (حتى 200 حرف).')).toBeInTheDocument();
    const details = within(dialog).getByLabelText(/^تفاصيل السبب/);
    await waitFor(() => expect(details).toHaveFocus());
    await user.type(details, 'ترتيب مع الإدارة (مثال)');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت الحالة.')).toBeInTheDocument();
    expect(requests.find((request) => request.method === 'POST')!.body).toMatchObject({
      employee_id: E2,
      punch_exempt: false,
      deduction_exempt: false,
      ramadan_reduced: true,
      reason_code: 'OTHER',
      reason_text: 'ترتيب مع الإدارة (مثال)',
    });
  });

  it('shows an exemption from deductions alone, keeps it in a change and never sends both exemptions', async () => {
    const rule = { id: 'eeeeeeee-0000-4000-8000-000000000002', employee_id: E1, punch_exempt: false, deduction_exempt: true, ramadan_reduced: false, effective_from: TODAY, effective_to: null, reason_code: 'FIELD', reason_text: null };
    let refused = true;
    const { client, requests } = fakeApi({
      'GET /v1/people/employees': () => jsonResponse(200, EMPLOYEES),
      'GET /v1/time/employee-rules': () => jsonResponse(200, { items: [rule] }),
      [`PUT /v1/time/employee-rules/${rule.id}`]: () =>
        refused
          ? jsonResponse(400, { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'deduction_exempt', code: 'EXEMPTION_TWICE' }] } })
          : jsonResponse(200, rule),
    });
    const { user } = renderScreen(<SpecialCasesPage />, { client, permissions: grantedPermissions(ALL) });
    const row = await screen.findByRole('listitem', { name: 'نورة (تجريبي)' });
    expect(within(row).getByText('معفى من البصمة: لا')).toBeInTheDocument();
    expect(within(row).getByText('معفى من خصومات الحضور: نعم')).toBeInTheDocument();

    await user.click(within(row).getByRole('button', { name: 'إجراءات نورة (تجريبي)' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تعديل' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل حالة نورة (تجريبي)' });
    const punch = within(dialog).getByRole('checkbox', { name: 'معفى من البصمة' });
    const deductions = within(dialog).getByRole('checkbox', { name: 'معفى من خصومات الحضور' });
    expect(deductions).toBeChecked();
    // One takes the place of the other.
    await user.click(punch);
    expect(deductions).not.toBeChecked();
    await user.click(deductions);
    expect(punch).not.toBeChecked();
    await user.click(within(dialog).getByRole('checkbox', { name: 'تخفيض ساعات رمضان' }));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText(/^للموظف إعفاء آخر في بعض هذه الأيام/)).toBeInTheDocument();
    refused = false;
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت الحالة.')).toBeInTheDocument();
    for (const { body } of requests.filter((request) => request.method === 'PUT')) {
      expect(body).toMatchObject({ punch_exempt: false, deduction_exempt: true, ramadan_reduced: true });
    }
  });

  it('shows the empty state', async () => {
    const { client } = fakeApi({
      'GET /v1/people/employees': () => jsonResponse(200, EMPLOYEES),
      'GET /v1/time/employee-rules': () => jsonResponse(200, { items: [] }),
    });
    renderScreen(<SpecialCasesPage />, { client, permissions: grantedPermissions(ALL) });
    expect(await screen.findByText('لا توجد حالات خاصة. كل الموظفين يخضعون للبصمة.')).toBeInTheDocument();
  });
});

describe('My schedule', () => {
  it('shows today with times, grace and punch window, an open day in hours, and never a draft', async () => {
    const days = [
      day(TODAY, { draft: { assignment_id: 'cccccccc-0000-4000-8000-000000000009', kind: 'TEMPORARY', shift_id: SPLIT_ID, rest_day: false } }),
      day(addDays(TODAY, 1), { temporary: true, source: 'TEMPORARY', pattern_name_ar: null, pattern_name_en: null, note: 'جرد (مثال)', periods: [{ weekday: 1, seq: 1, start_time: '07:00', end_time: '15:00', ends_next_day: false, unpaid_break_minutes: 0 }] }),
      day(addDays(TODAY, 2), { pattern_kind: 'OPEN', shift_id: FLEX_ID, pattern_name_ar: FLEX.name_ar, pattern_name_en: FLEX.name_en, periods: [], open_required_minutes: 480 }),
      day(addDays(TODAY, 3), { rest_day: true }),
    ];
    const { client, requests } = fakeApi({ 'GET /v1/me/schedule': () => jsonResponse(200, { employee_id: E1, from: TODAY, to: addDays(TODAY, 13), days }) });
    renderScreen(<MySchedulePage />, { client });
    const today = await screen.findByRole('region', { name: /^اليوم، / });
    expect(within(today).getByText('الدوام المكتبي (مثال)')).toBeInTheDocument();
    expect(within(today).getByText('8:00 ص – 5:00 م')).toBeInTheDocument();
    expect(within(today).getByText('السماحية 15 دقيقة · البصمة من 7:00 ص')).toBeInTheDocument();
    const list = screen.getByRole('region', { name: 'الأيام القادمة' });
    expect(within(list).getByText('مؤقت: أوقات مخصّصة')).toBeInTheDocument();
    expect(within(list).getByText('ملاحظة: «جرد (مثال)»')).toBeInTheDocument();
    expect(within(list).getByText('8 ساعات خلال اليوم')).toBeInTheDocument();
    expect(within(list).getByText('راحة')).toBeInTheDocument();
    expect(screen.queryByText(/مسودة/)).toBeNull();
    const call = requests.find((request) => request.path === '/v1/me/schedule')!;
    expect(call.query.get('from')).toBe(TODAY);
    expect(call.query.get('to')).toBe(addDays(TODAY, 13));
    expect(call.query.has('include_drafts')).toBe(false);
  });

  it('says so when there is no schedule, and when the account is not linked', async () => {
    const none = fakeApi({ 'GET /v1/me/schedule': () => jsonResponse(200, { employee_id: E1, from: TODAY, to: TODAY, days: [day(TODAY, { source: 'NONE', shift_id: null })] }) });
    const first = renderScreen(<MySchedulePage />, { client: none.client });
    expect(await screen.findByText('لا يوجد دوام محدد لك. تواصل مع الموارد البشرية.')).toBeInTheDocument();
    first.unmount();
    const unlinked = fakeApi({ 'GET /v1/me/schedule': () => errorResponse(404, 'NOT_FOUND') });
    renderScreen(<MySchedulePage />, { client: unlinked.client });
    expect(await screen.findByText('حسابك غير مرتبط بملف موظف')).toBeInTheDocument();
  });
});

describe('Attendance day of an exempt employee', () => {
  it('reads «معفى من البصمة» instead of absent or late', () => {
    const { client } = fakeApi({});
    renderScreen(<DayStatusBadge day={{ status: 'ABSENT', late_minutes: 0, exempt: true }} />, { client });
    expect(screen.getByText('معفى من البصمة')).toBeInTheDocument();
    expect(screen.queryByText('غائب')).toBeNull();
  });

  it('exempt from deductions alone: the day keeps its result, and nothing is deducted for it (T-0284)', () => {
    const { client } = fakeApi({});
    const day = { status: 'ABSENT' as const, late_minutes: 0, early_leave_minutes: 0, missing_punch: false, deduction_exempt: true };
    renderScreen(<><DayStatusBadge day={day} /><NoDeductionNote day={day} /></>, { client });
    expect(screen.getByText('غائب')).toBeInTheDocument();
    expect(screen.getByText('لا يُخصم شيء بسبب الحضور، فهو معفى')).toBeInTheDocument();
  });
});
