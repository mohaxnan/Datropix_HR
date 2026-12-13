#!/usr/bin/env node
// LOCAL DEMO ONLY, SYNTHETIC DATA ONLY. Seeds the screens added after the Rust demo seeds (shifts & roster T-0144,
// request designer T-0147, tasks) THROUGH THE RUNNING API as tenant.admin, so every row passes the same validation
// as a click in the app. No compiling needed (works with `demo-up.sh --prebuilt`). Idempotent: every item is looked
// up first by its (invented) English name and created only when missing, so it runs safely on a fresh database AND
// on one seeded by an older demo. Prints counts only.
//
//   DEMO_SEED_TOKEN=<session token of tenant.admin> node seed-modules.mjs --base http://127.0.0.1:58300 \
//        --origin http://localhost:5180
//
// The token is a throwaway session row written by scripts/demo-up.sh (or .github/workflows/perf.yml) and deleted
// afterwards; it is read from the environment, never from argv. What it writes:
//   - 4 work patterns (evening, split, night, flexible hours) and a roster: standing + temporary + one rest day,
//     published (employees get the "schedule published" notice), plus one standing change left as a DRAFT;
//   - 7 tasks in every state (OPEN, IN_PROGRESS, WAITING, DONE, CANCELLED, one with a checklist);
//   - 1 company-defined request type "Business trip" with a 5-field form, PUBLISHED (fallback chain: HR admin).
import { parseArgs } from 'node:util';

const SESSION_COOKIE = '__Host-datropix_session';
const DEMO_USER = (n) => `d3000000-0000-4000-b000-00000000000${n}`; // fixed ids of infra/docker/demo/seed.sql
const USERS = { admin: DEMO_USER(1), employee: DEMO_USER(2), hr: DEMO_USER(3), manager: DEMO_USER(5) };

const { values: opts } = parseArgs({
  options: { base: { type: 'string' }, origin: { type: 'string' } },
});
const token = process.env.DEMO_SEED_TOKEN;
if (!opts.base || !opts.origin || !token) {
  console.error('usage: DEMO_SEED_TOKEN=<token> node seed-modules.mjs --base <api url> --origin <web origin>');
  process.exit(2);
}

// --- dates (company time zone: Asia/Riyadh, UTC+3, no DST) ----------------------------------------------------
const riyadhToday = new Date(Date.now() + 3 * 3600 * 1000);
const day = (offset) => {
  const d = new Date(Date.UTC(riyadhToday.getUTCFullYear(), riyadhToday.getUTCMonth(), riyadhToday.getUTCDate() + offset));
  return d.toISOString().slice(0, 10);
};

// --- http -------------------------------------------------------------------------------------------------------
let csrf = null;
class ApiError extends Error {}
async function call(method, path, body) {
  const headers = { cookie: `${SESSION_COOKIE}=${token}`, accept: 'application/json' };
  if (method !== 'GET') {
    headers['x-csrf-token'] = csrf;
    headers.origin = opts.origin;
    headers['content-type'] = 'application/json';
  }
  const response = await fetch(opts.base + path, { method, headers, body: body ? JSON.stringify(body) : undefined });
  const text = await response.text();
  let json = null;
  try { json = text ? JSON.parse(text) : null; } catch { json = null; }
  if (!response.ok) {
    // Error codes and field paths only (the standard error format); never echo a request body.
    const error = json?.error ?? {};
    const fields = (error.details ?? []).map((f) => `${f.field}:${f.code}`).join(', ');
    throw new ApiError(`${method} ${path.split('?')[0]} → ${response.status} ${error.code ?? ''} ${fields}`.trim());
  }
  return json;
}
const get = (path) => call('GET', path);
const post = (path, body) => call('POST', path, body ?? {});
const put = (path, body) => call('PUT', path, body);
const items = (body) => (Array.isArray(body) ? body : body?.items ?? []);

// --- 1. shifts & roster -------------------------------------------------------------------------------------------
const SUN_THU = [7, 1, 2, 3, 4]; // ISO weekdays: Sunday … Thursday
const fixed = (start, end, days = SUN_THU, extra = {}) => days.map((weekday) => ({ weekday, start_time: start, end_time: end, ...extra }));
const PATTERNS = [
  {
    name_ar: 'الدوام المسائي', name_en: 'Evening shift', kind: 'FIXED',
    note: 'Customer service desk, second half of the day.',
    periods: fixed('14:00', '22:00'), late_grace_minutes: 10,
  },
  {
    name_ar: 'الدوام المجزأ', name_en: 'Split shift', kind: 'FIXED',
    note: 'Showroom hours: morning and evening periods.',
    periods: [...fixed('08:00', '12:00'), ...fixed('16:00', '20:00')], late_grace_minutes: 15,
  },
  {
    name_ar: 'الدوام الليلي', name_en: 'Night shift', kind: 'FIXED',
    note: 'Warehouse receiving; ends the next morning.',
    periods: fixed('22:00', '06:00', [6, 7, 1, 2, 3]), late_grace_minutes: 15,
  },
  {
    name_ar: 'ساعات مرنة', name_en: 'Flexible hours', kind: 'OPEN',
    note: 'Eight hours a day between 07:00 and 19:00.',
    work_days: SUN_THU, open_mode: 'DAILY', open_required_minutes: 480, open_earliest: '07:00', open_latest: '19:00',
  },
];

async function seedShifts(summary) {
  const existing = new Map(items(await get('/v1/time/patterns')).map((p) => [p.name_en, p.id]));
  const ids = {};
  for (const pattern of PATTERNS) {
    if (existing.has(pattern.name_en)) {
      ids[pattern.name_en] = existing.get(pattern.name_en);
      continue;
    }
    ids[pattern.name_en] = (await post('/v1/time/patterns', pattern)).id;
    summary.patterns += 1;
  }

  // The roster is seeded once: a published row of the evening pattern means it is there already.
  const published = items(await get(`/v1/time/shift-assignments?shift_id=${ids['Evening shift']}`));
  if (published.length > 0) return;

  const members = items(await get('/v1/access/users?limit=100'));
  const demoEmployee = members.find((m) => m.user_id === USERS.employee)?.employee?.id;
  const people = items(await get('/v1/people/employees?limit=100'))
    .filter((e) => e.status === 'ACTIVE' && e.id !== demoEmployee)
    .map((e) => e.id);
  if (people.length < 11) throw new ApiError(`roster: needs 11 active employees, found ${people.length}`);
  const from = day(1);
  const until = day(40);
  const mine = demoEmployee ? [demoEmployee] : [];
  const everyone = [...people.slice(0, 11), ...mine];
  // A re-run after a half-finished one: drop only this seed's own leftover drafts.
  await post('/v1/time/roster/discard', { from, to: until, employee_ids: everyone });

  const changes = [
    { kind: 'STANDING', shift_id: ids['Evening shift'], employee_ids: people.slice(0, 4), from,
      note: 'Customer service desk from tomorrow.' },
    { kind: 'TEMPORARY', shift_id: ids['Split shift'], employee_ids: [...mine, ...people.slice(4, 6)], from, to: day(14),
      weekdays: SUN_THU, note: 'Showroom season, two weeks.' },
    { kind: 'TEMPORARY', rest_day: true, employee_ids: [people[6]], from: day(3), to: day(3),
      note: 'Rest day in return for the weekend stock count.' },
    { kind: 'STANDING', shift_id: ids['Flexible hours'], employee_ids: people.slice(7, 9), from,
      note: 'Flexible hours agreed with the manager.' },
  ];
  for (const change of changes) {
    summary.roster += items(await post('/v1/time/roster/changes', change)).length;
  }
  const result = await post('/v1/time/roster/publish', { from, to: until, employee_ids: everyone });
  summary.published += result.published ?? 0;
  // Left as a DRAFT on purpose: the roster screen shows its "unpublished changes" bar.
  summary.drafts += items(await post('/v1/time/roster/changes', {
    kind: 'STANDING', shift_id: ids['Night shift'], employee_ids: people.slice(9, 11), from: day(7),
    note: 'Night receiving team, from next week.',
  })).length;
}

// --- 2. tasks -----------------------------------------------------------------------------------------------------
async function seedTasks(summary, me) {
  const members = items(await get('/v1/access/users?limit=100'));
  const membership = (user) => members.find((m) => m.user_id === user)?.membership_id;
  const hr = membership(USERS.hr);
  const manager = membership(USERS.manager);
  const TASKS = [
    { title: 'Review next month\'s shift roster', assignee: me, priority: 'HIGH', due: 3, then: [['start']] },
    { title: 'Collect quotes for the new office chairs', assignee: me, priority: 'NORMAL', due: 10,
      then: [['wait', 'Waiting for the second supplier quote.']] },
    { title: 'Update the emergency contact list', assignee: me, priority: 'LOW', due: 2, then: [['start'], ['done']] },
    { title: 'Book the team-building venue', assignee: me, priority: 'NORMAL', due: 20,
      then: [['cancel', 'The event moved to next quarter.']] },
    { title: 'Prepare the onboarding pack for the new accountant', assignee: hr ?? me, priority: 'HIGH', due: 5,
      checklist: ['Laptop and accounts requested', 'Welcome letter printed', 'First-week plan shared'], checklist_closes: true },
    { title: 'Approve overtime of the warehouse team', assignee: manager ?? me, priority: 'URGENT', due: 1 },
    { title: 'Check the expiring documents of this month', assignee: hr ?? me, priority: 'NORMAL', due: 7 },
  ];
  const seen = new Set(items(await get('/v1/tasks?view=ALL&include_closed=true&limit=100')).map((t) => t.title));
  for (const spec of TASKS) {
    if (seen.has(spec.title)) continue;
    let task = await post('/v1/tasks', {
      title: spec.title,
      details: 'Synthetic demo task.',
      assignee_membership_id: spec.assignee,
      priority: spec.priority,
      due_on: day(spec.due),
      checklist: spec.checklist ?? [],
      checklist_closes: spec.checklist_closes ?? false,
    });
    summary.tasks += 1;
    for (const [action, reason] of spec.then ?? []) {
      task = await post(`/v1/tasks/${task.id}/${action}`, { version: task.version, ...(reason ? { reason } : {}) });
    }
  }
}

// --- 3. a company-defined request type (request designer) ---------------------------------------------------------
const TRIP = {
  name_ar: 'طلب رحلة عمل', name_en: 'Business trip request', category: 'SERVICES',
  description_ar: 'اطلب الموافقة قبل السفر في مهمة عمل.', description_en: 'Ask for approval before travelling for work.',
};
const TRIP_FIELDS = [
  { field_type: 'DATE_RANGE', label_ar: 'تاريخ الرحلة', label_en: 'Trip dates', required: true, max_days: 30 },
  { field_type: 'SHORT_TEXT', label_ar: 'المدينة', label_en: 'Destination city', required: true, max_length: 80 },
  {
    field_type: 'SINGLE_CHOICE', label_ar: 'الغرض', label_en: 'Purpose', required: true,
    options: [
      { label_ar: 'زيارة عميل', label_en: 'Client visit' },
      { label_ar: 'تدريب', label_en: 'Training' },
      { label_ar: 'معرض', label_en: 'Exhibition' },
    ],
  },
  { field_type: 'YES_NO', label_ar: 'يحتاج حجز فندق', label_en: 'Hotel booking needed', default_yes: true },
  { field_type: 'LONG_TEXT', label_ar: 'ملاحظات', label_en: 'Notes', max_length: 500 },
];

async function seedRequestType(summary) {
  let type = items(await get('/v1/approvals/request-types')).find((t) => t.name_en === TRIP.name_en);
  if (type?.lifecycle === 'PUBLISHED') return;
  if (!type) type = await post('/v1/approvals/request-types', TRIP);
  await put(`/v1/approvals/request-types/${type.id}/form`, { fields: TRIP_FIELDS });
  const check = await post(`/v1/approvals/request-types/${type.id}/publish/check`);
  if (check.errors?.length) throw new ApiError(`request type: publish check ${check.errors.map((e) => e.code).join(', ')}`);
  await post(`/v1/approvals/request-types/${type.id}/publish`, { expected_draft_version: check.next_version });
  summary.request_types += 1;
}

// --- main -----------------------------------------------------------------------------------------------------------
const summary = { patterns: 0, roster: 0, published: 0, drafts: 0, tasks: 0, request_types: 0 };
try {
  const session = await get('/v1/auth/session');
  csrf = session.csrf_token;
  if (!csrf || !session.membership_id) throw new ApiError('no session (token not accepted)');
  await seedShifts(summary);
  await seedTasks(summary, session.membership_id);
  await seedRequestType(summary);
} catch (error) {
  console.error(`seed-modules: ${error instanceof ApiError ? error.message : error}`);
  process.exit(1);
}
console.log(
  `demo modules seed: ${summary.patterns} patterns, ${summary.roster} roster changes (${summary.published} published, ` +
    `${summary.drafts} left as draft), ${summary.tasks} tasks, ${summary.request_types} request types created`,
);
