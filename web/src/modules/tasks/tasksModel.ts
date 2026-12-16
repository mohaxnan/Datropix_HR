import type { TaskListQuery } from './tasksApi';
import {
  type NewTaskInput,
  OPEN_TASK_STATES,
  PROOF_MODES,
  type TaskBulkResult,
  type TaskClosure,
  type TaskListItem,
  type TaskPriority,
  TASK_PRIORITIES,
  TASK_RECORD_TYPES,
  TASK_SOURCES,
  TASK_STATES,
  type TaskProofMode,
  type TaskRecordLink,
  type TaskRecordType,
  type TaskRepeatEnd,
  type TaskRepeatFrequency,
  type TaskRepeatInput,
  type TaskSource,
  type TaskState,
  type TaskView,
} from './tasksTypes';

// ─── Limits (contract descriptions + spec 11 §3–§4) ────────────────────────────────────────────────
export const TITLE_MIN = 3;
export const TITLE_MAX = 200;
export const DETAILS_MAX = 4000;
export const CHECKLIST_MAX_ITEMS = 50;
export const CHECKLIST_TEXT_MAX = 200;
export const COMMENT_MAX = 2000;
export const MENTIONS_MAX = 20;
export const WAIT_REASON_MAX = 300;
export const REASSIGN_REASON_MAX = 300;
export const CANCEL_REASON_MAX = 300;
export const UNPROVEN_REASON_MIN = 10;
export const UNPROVEN_REASON_MAX = 500;
export const REPEAT_INTERVAL_MAX = 365;
export const REPEAT_COUNT_MAX = 500;
export const BULK_MAX = 100;
/** «منجزة» on the board: the last 14 days only (spec 11 §2). */
export const BOARD_DONE_DAYS = 14;
/** Nav badge cap (spec 11 §9.1). */
export const BADGE_CAP = 99;

// ─── List filters: URL ⇄ API query ─────────────────────────────────────────────────────────────────
export type DueFilter = NonNullable<TaskListQuery['due']>;
export const DUE_FILTERS: readonly DueFilter[] = ['OVERDUE', 'TODAY', 'THIS_WEEK', 'NONE'];
export type LayoutMode = 'list' | 'board';

/** What `/tasks?…` carries. Every filter lives in the URL (shareable, Back works). */
export interface TaskFilters {
  tab: TaskView;
  layout: LayoutMode;
  q: string;
  state: TaskState | null;
  source: TaskSource | null;
  priority: TaskPriority | null;
  due: DueFilter | null;
  proof: TaskProofMode | null;
  pool: boolean;
  assignee: string | null;
  subject: string | null;
}

export const DEFAULT_FILTERS: TaskFilters = {
  tab: 'MINE',
  layout: 'list',
  q: '',
  state: null,
  source: null,
  priority: null,
  due: null,
  proof: null,
  pool: false,
  assignee: null,
  subject: null,
};

const TAB_PARAM: Record<TaskView, string> = { MINE: 'mine', GIVEN: 'given', RECEIVED: 'told', ALL: 'all' };

function oneOf<T extends string>(value: string | null, allowed: readonly T[]): T | null {
  return value && (allowed as readonly string[]).includes(value) ? (value as T) : null;
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
function uuidOrNull(value: string | null): string | null {
  return value && UUID.test(value) ? value.toLowerCase() : null;
}

export function parseFilters(search: string): TaskFilters {
  const params = new URLSearchParams(search);
  const tabParam = params.get('tab');
  const tab = (Object.keys(TAB_PARAM) as TaskView[]).find((key) => TAB_PARAM[key] === tabParam) ?? 'MINE';
  return {
    tab,
    layout: params.get('view') === 'board' ? 'board' : 'list',
    q: (params.get('q') ?? '').slice(0, 100),
    state: oneOf(params.get('state'), TASK_STATES),
    source: oneOf(params.get('source'), TASK_SOURCES),
    priority: oneOf(params.get('priority'), TASK_PRIORITIES),
    due: oneOf(params.get('due'), DUE_FILTERS),
    proof: oneOf(params.get('proof'), PROOF_MODES),
    pool: params.get('pool') === '1',
    assignee: uuidOrNull(params.get('assignee')),
    subject: uuidOrNull(params.get('subject')),
  };
}

/** The `?query` for `/tasks` (defaults left out, so a plain `/tasks` stays plain). */
export function filtersToSearch(filters: TaskFilters): string {
  const params = new URLSearchParams();
  if (filters.tab !== 'MINE') params.set('tab', TAB_PARAM[filters.tab]);
  if (filters.layout === 'board') params.set('view', 'board');
  if (filters.q.trim()) params.set('q', filters.q.trim());
  if (filters.state) params.set('state', filters.state);
  if (filters.source) params.set('source', filters.source);
  if (filters.priority) params.set('priority', filters.priority);
  if (filters.due) params.set('due', filters.due);
  if (filters.proof) params.set('proof', filters.proof);
  if (filters.pool) params.set('pool', '1');
  if (filters.assignee) params.set('assignee', filters.assignee);
  if (filters.subject) params.set('subject', filters.subject);
  const text = params.toString();
  return text ? `?${text}` : '';
}

/** How many of the optional filters are set (the «تصفية (n)» button). Tab, layout and search excluded. */
export function activeFilterCount(filters: TaskFilters): number {
  return [filters.state, filters.source, filters.priority, filters.due, filters.proof, filters.assignee, filters.subject].filter(
    Boolean,
  ).length + (filters.pool ? 1 : 0);
}

export function clearFilters(filters: TaskFilters): TaskFilters {
  return { ...DEFAULT_FILTERS, tab: filters.tab, layout: filters.layout };
}

/** The API query of the list (the board asks for open tasks and for recent DONE ones separately). */
export function toListQuery(filters: TaskFilters): TaskListQuery {
  const q = filters.q.trim();
  // Only done tasks are in this list, and a receiver is shown little of them: nothing to filter by.
  if (filters.tab === 'RECEIVED') return { view: 'RECEIVED', include_closed: true, q: q ? q : undefined, limit: 50 };
  return {
    view: filters.tab,
    state: filters.state ?? undefined,
    source: filters.source ?? undefined,
    priority: filters.priority ?? undefined,
    due: filters.due ?? undefined,
    proof_mode: filters.proof ?? undefined,
    pool_only: filters.pool || undefined,
    // The assignee filter only means something where the tasks are not all mine (spec 11 §1).
    assignee_membership_id: filters.tab !== 'MINE' ? (filters.assignee ?? undefined) : undefined,
    subject_employee_id: filters.subject ?? undefined,
    q: q ? q : undefined,
    limit: 50,
  };
}

// ─── Task facts ────────────────────────────────────────────────────────────────────────────────────
export function isOpenState(state: TaskState): boolean {
  return OPEN_TASK_STATES.includes(state);
}

/** «كيف تُنجز هذه المهمة» (spec 11 §3.1): which of the three texts applies. */
export function proofKind(task: Pick<TaskListItem, 'proof_mode'>): 'record' | 'checklist' | 'self' {
  return task.proof_mode === 'RECORD' ? 'record' : task.proof_mode === 'CHECKLIST' ? 'checklist' : 'self';
}

/** The chip on a closed task: DONE closures + CANCELLED reasons (`TaskClosure`). */
export function closureTone(closedAs: TaskClosure): 'success' | 'warning' | 'muted' {
  if (closedAs === 'UNPROVEN') return 'warning';
  if (closedAs === 'PROVEN' || closedAs === 'CHECKLIST' || closedAs === 'SELF') return 'success';
  return 'muted';
}

/** Days → a short overdue line («متأخرة يومين»); null when not overdue. 0 = due today. */
export function overdueDays(task: Pick<TaskListItem, 'overdue_days' | 'state'>): number | null {
  if (!isOpenState(task.state)) return null;
  return typeof task.overdue_days === 'number' && task.overdue_days > 0 ? task.overdue_days : null;
}

export function isDueToday(task: Pick<TaskListItem, 'overdue_days' | 'state'>): boolean {
  return isOpenState(task.state) && task.overdue_days === 0;
}

/** The copy key of a seeded automatic title (`tasks.auto.loan_disburse` → `auto.loan_disburse`). */
export function titleKeyOf(titleKey: string | null | undefined): string | null {
  if (!titleKey) return null;
  const key = titleKey.startsWith('tasks.') ? titleKey.slice('tasks.'.length) : titleKey;
  return /^[a-z0-9_.]+$/.test(key) ? key : null;
}

export function formatBadge(count: number): string {
  return count > BADGE_CAP ? `${BADGE_CAP}+` : String(count);
}

/** The short task number for screen readers / links stays as sent (`TSK-2026-000231`). */
export function taskHref(taskId: string): string {
  return `/tasks/${taskId}`;
}

/**
 * Where the linked record lives in the web app (spec 11 §3.1 «فتح {record}»). Null when the app has no
 * page for that record yet (the card then shows the record without a link).
 */
export function recordHref(record: TaskRecordLink, subjectEmployeeId?: string | null): string | null {
  switch (record.type) {
    case 'REQUEST':
    case 'LEAVE_REQUEST':
      return `/requests/${record.id}`;
    case 'LOAN':
      return `/loans/${record.id}`;
    case 'VIOLATION':
      return `/discipline/violations/${record.id}`;
    case 'PAYROLL_RUN':
      return `/payroll/runs/${record.id}`;
    case 'EOS_SETTLEMENT':
      return `/eos/settlements/${record.id}`;
    case 'EMPLOYEE':
      return `/people/employees/${record.id}`;
    case 'IDENTITY_DOCUMENT':
      return subjectEmployeeId ? `/people/employees/${subjectEmployeeId}?tab=documents` : null;
    case 'CUSTODY_ASSIGNMENT':
      return subjectEmployeeId ? `/people/employees/${subjectEmployeeId}?tab=custody` : '/custody/assets';
    case 'LETTER':
      return '/letters/manage';
    default:
      return null;
  }
}

export function isRecordType(value: string | null): value is TaskRecordType {
  return !!value && (TASK_RECORD_TYPES as readonly string[]).includes(value);
}

// ─── Board ─────────────────────────────────────────────────────────────────────────────────────────
export type BoardColumn = 'OPEN' | 'IN_PROGRESS' | 'WAITING' | 'DONE';
export const BOARD_COLUMNS: readonly BoardColumn[] = ['OPEN', 'IN_PROGRESS', 'WAITING', 'DONE'];

/** What moving a card to a column means (spec 11 §2: a move = the matching action of §3.2). */
export type MoveOutcome =
  | { kind: 'start' }
  | { kind: 'wait' }
  | { kind: 'done'; confirmUnticked: boolean }
  /** The task asks for a result: its form opens first (T-0199). */
  | { kind: 'answer' }
  | { kind: 'refused'; reason: 'needs_proof' | 'needs_checklist' | 'items_first' | 'not_allowed' }
  | { kind: 'none' };

export function moveOutcome(
  task: Pick<TaskListItem, 'state' | 'proof_mode' | 'checklist_total' | 'checklist_done' | 'asks_result'>,
  to: BoardColumn,
): MoveOutcome {
  if (task.state === to) return { kind: 'none' };
  if (!isOpenState(task.state)) return { kind: 'refused', reason: 'not_allowed' };
  switch (to) {
    case 'IN_PROGRESS':
      return { kind: 'start' };
    case 'WAITING':
      return { kind: 'wait' };
    case 'DONE':
      if (task.proof_mode === 'RECORD') return { kind: 'refused', reason: 'needs_proof' };
      if (task.proof_mode === 'CHECKLIST') return { kind: 'refused', reason: 'needs_checklist' };
      if (task.asks_result) return task.checklist_done < task.checklist_total ? { kind: 'refused', reason: 'items_first' } : { kind: 'answer' };
      return { kind: 'done', confirmUnticked: task.checklist_done < task.checklist_total };
    default:
      // Back to «جديدة» is not an action of the contract.
      return { kind: 'refused', reason: 'not_allowed' };
  }
}

/** The columns a card may be moved to from its own state (the «نقل إلى» menu). */
export function moveTargets(task: Pick<TaskListItem, 'state' | 'proof_mode'>): BoardColumn[] {
  if (!isOpenState(task.state)) return [];
  return BOARD_COLUMNS.filter((column) => column !== task.state && column !== 'OPEN');
}

export type BoardGrouping = 'state' | 'priority' | 'assignee';

/** A DONE task is shown on the board only when it closed within the last 14 days (`updated_at` stands in). */
export function isRecentlyDone(task: Pick<TaskListItem, 'state' | 'updated_at'>, now: number = Date.now()): boolean {
  if (task.state !== 'DONE') return false;
  const at = Date.parse(task.updated_at);
  return Number.isFinite(at) && now - at <= BOARD_DONE_DAYS * 24 * 60 * 60 * 1000;
}

// ─── New task form ─────────────────────────────────────────────────────────────────────────────────
export type AssigneeKind = 'person' | 'role';

export interface RepeatValues {
  frequency: TaskRepeatFrequency | 'NONE';
  intervalDays: string;
  weekdays: number[];
  monthDay: string;
  ends: TaskRepeatEnd;
  endsAfter: string;
  endsOn: string;
}

export interface NewTaskValues {
  templateId: string;
  title: string;
  details: string;
  assigneeKind: AssigneeKind;
  assignee: string;
  poolRole: string;
  subject: string;
  record: TaskRecordLink | null;
  closeOnRecord: boolean;
  dueOn: string;
  dueTime: string;
  priority: TaskPriority;
  checklist: string[];
  checklistCloses: boolean;
  repeat: RepeatValues;
}

export const EMPTY_REPEAT: RepeatValues = {
  frequency: 'NONE',
  intervalDays: '',
  weekdays: [],
  monthDay: '',
  ends: 'NEVER',
  endsAfter: '',
  endsOn: '',
};

export function emptyTaskValues(me: string | null, prefill: Partial<NewTaskValues> = {}): NewTaskValues {
  return {
    templateId: '',
    title: '',
    details: '',
    assigneeKind: 'person',
    assignee: me ?? '',
    poolRole: '',
    subject: '',
    record: null,
    closeOnRecord: false,
    dueOn: '',
    dueTime: '',
    priority: 'NORMAL',
    checklist: [],
    checklistCloses: false,
    repeat: EMPTY_REPEAT,
    ...prefill,
  };
}

export type NewTaskField =
  | 'title'
  | 'details'
  | 'assignee'
  | 'poolRole'
  | 'dueOn'
  | 'dueTime'
  | 'checklist'
  | 'intervalDays'
  | 'weekdays'
  | 'monthDay'
  | 'endsAfter'
  | 'endsOn'
  | 'repeat';

/** Error = an i18n key under `form.err.*` (the dialog renders it). */
export type NewTaskErrors = Partial<Record<NewTaskField, string>> & { checklistItems?: Array<string | undefined> };

function intIn(raw: string, min: number, max: number): number | null {
  if (!/^\d+$/.test(raw.trim())) return null;
  const value = Number(raw.trim());
  return value >= min && value <= max ? value : null;
}

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;

/**
 * Checks the «مهمة جديدة» form (spec 11 §4) and builds the contract body. The server checks again
 * (reach D6, record target state, dates in the company's timezone).
 */
export function validateNewTask(values: NewTaskValues, today: string): { errors: NewTaskErrors; input: NewTaskInput | null } {
  const errors: NewTaskErrors = {};
  const title = values.title.trim();
  if (title.length < TITLE_MIN) errors.title = title ? 'title_short' : 'required';
  else if (title.length > TITLE_MAX) errors.title = 'title_long';
  if (values.details.length > DETAILS_MAX) errors.details = 'details_long';
  if (values.assigneeKind === 'person' && !values.assignee) errors.assignee = 'required';
  if (values.assigneeKind === 'role' && !values.poolRole) errors.poolRole = 'required';
  if (values.dueOn && values.dueOn < today) errors.dueOn = 'past';
  if (values.dueTime && !TIME.test(values.dueTime)) errors.dueTime = 'time';
  if (values.dueTime && !values.dueOn) errors.dueOn = 'required_for_time';

  const items = values.checklist.map((item) => item.trim());
  const itemErrors = items.map((item) => (!item ? 'required' : item.length > CHECKLIST_TEXT_MAX ? 'item_long' : undefined));
  if (itemErrors.some(Boolean)) errors.checklistItems = itemErrors;
  if (items.length > CHECKLIST_MAX_ITEMS) errors.checklist = 'checklist_limit';
  if (values.checklistCloses && items.length === 0) errors.checklist = 'checklist_needed';

  const repeat = validateRepeat(values.repeat, values.dueOn, errors);
  if (repeat === undefined && values.repeat.frequency !== 'NONE' && !values.dueOn) errors.dueOn = 'required_for_repeat';

  const hasErrors = Object.keys(errors).length > 0;
  if (hasErrors) return { errors, input: null };
  const input: NewTaskInput = {
    title,
    details: values.details.trim() ? values.details : null,
    assignee_membership_id: values.assigneeKind === 'person' ? values.assignee : null,
    pool_role_id: values.assigneeKind === 'role' ? values.poolRole : null,
    subject_employee_id: values.subject || null,
    record: values.record,
    close_on_record: !!values.record && values.closeOnRecord,
    due_on: values.dueOn || null,
    due_at: values.dueOn && values.dueTime ? saudiInstant(values.dueOn, values.dueTime) : null,
    priority: values.priority,
    checklist: items,
    checklist_closes: items.length > 0 && values.checklistCloses && !(values.record && values.closeOnRecord),
    template_id: values.templateId || null,
    repeat: repeat ?? null,
  };
  return { errors: {}, input };
}

/** A civil date + "HH:MM" in Saudi time (UTC+3, no daylight saving) → a UTC instant. */
export function saudiInstant(date: string, time: string): string {
  const [hours, minutes] = time.split(':').map(Number) as [number, number];
  const at = new Date(`${date}T00:00:00Z`);
  at.setUTCHours(hours - 3, minutes, 0, 0);
  return at.toISOString().replace('.000Z', 'Z');
}

/** `undefined` = no repeat (or the repeat part has errors — then `errors` says so). */
export function validateRepeat(values: RepeatValues, dueOn: string, errors: NewTaskErrors): TaskRepeatInput | undefined {
  if (values.frequency === 'NONE') return undefined;
  if (!dueOn) {
    errors.dueOn = 'required_for_repeat';
    return undefined;
  }
  const before = Object.keys(errors).length;
  const repeat: TaskRepeatInput = { frequency: values.frequency, ends: values.ends };
  if (values.frequency === 'EVERY_N_DAYS') {
    const n = intIn(values.intervalDays, 1, REPEAT_INTERVAL_MAX);
    if (n === null) errors.intervalDays = 'interval';
    else repeat.interval_days = n;
  }
  if (values.frequency === 'WEEKLY') {
    if (values.weekdays.length === 0) errors.weekdays = 'weekdays';
    else repeat.weekdays = [...values.weekdays].sort((a, b) => a - b);
  }
  if (values.frequency === 'MONTHLY') {
    const day = intIn(values.monthDay, 1, 31);
    if (day === null) errors.monthDay = 'month_day';
    else repeat.month_day = day;
  }
  if (values.ends === 'AFTER_COUNT') {
    const count = intIn(values.endsAfter, 1, REPEAT_COUNT_MAX);
    if (count === null) errors.endsAfter = 'ends_after';
    else repeat.ends_after = count;
  }
  if (values.ends === 'ON_DATE') {
    if (!values.endsOn) errors.endsOn = 'required';
    else if (values.endsOn < dueOn) errors.endsOn = 'ends_before_due';
    else repeat.ends_on = values.endsOn;
  }
  return Object.keys(errors).length > before ? undefined : repeat;
}

/** Day of the month of a civil date (the monthly repeat default). */
export function dayOfMonth(date: string): string {
  return /^\d{4}-\d{2}-(\d{2})$/.test(date) ? String(Number(date.slice(8))) : '';
}

/** ISO weekday (1 = Monday … 7 = Sunday) of a civil date. */
export function isoWeekday(date: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return null;
  const day = new Date(`${date}T00:00:00Z`).getUTCDay();
  return day === 0 ? 7 : day;
}

// ─── Reasons ───────────────────────────────────────────────────────────────────────────────────────
export type ReasonAction = 'wait' | 'cancel' | 'reopen' | 'close-unproven';

export const REASON_LIMITS: Record<ReasonAction, { min: number; max: number }> = {
  wait: { min: 1, max: WAIT_REASON_MAX },
  cancel: { min: 1, max: CANCEL_REASON_MAX },
  reopen: { min: 1, max: CANCEL_REASON_MAX },
  'close-unproven': { min: UNPROVEN_REASON_MIN, max: UNPROVEN_REASON_MAX },
};

/** An i18n key under `form.err.*`, or undefined when the reason is fine. */
export function reasonError(action: ReasonAction, reason: string): string | undefined {
  const { min, max } = REASON_LIMITS[action];
  const text = reason.trim();
  if (!text) return 'required';
  if (text.length < min) return 'reason_short';
  if (text.length > max) return 'reason_long';
  return undefined;
}

// ─── Comments and mentions ─────────────────────────────────────────────────────────────────────────
/** A person who can be mentioned: membership + the label written after «@». */
export interface MentionCandidate {
  membershipId: string;
  label: string;
}

/** The query after the last «@» before the caret (null when the caret is not in a mention). */
export function mentionQuery(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const at = before.lastIndexOf('@');
  if (at < 0) return null;
  if (at > 0 && !/\s/.test(before[at - 1]!)) return null;
  const query = before.slice(at + 1);
  if (query.length > 40 || /\n/.test(query)) return null;
  return { start: at, query };
}

/** Only the mentions whose «@label» is still in the text are sent (deleting the text drops the mention). */
export function mentionsInText(text: string, chosen: readonly MentionCandidate[]): string[] {
  const ids = chosen.filter((c) => text.includes(`@${c.label}`)).map((c) => c.membershipId);
  return [...new Set(ids)].slice(0, MENTIONS_MAX);
}

export function filterCandidates(candidates: readonly MentionCandidate[], query: string): MentionCandidate[] {
  const q = query.trim().toLowerCase();
  return candidates.filter((c) => !q || c.label.toLowerCase().includes(q)).slice(0, 8);
}

export function commentError(text: string): string | undefined {
  const body = text.trim();
  if (!body) return 'required';
  if (body.length > COMMENT_MAX) return 'comment_long';
  return undefined;
}

/** A comment may be edited by its author for 15 minutes (the server says 409 EDIT_WINDOW_PASSED after). */
export const COMMENT_EDIT_MINUTES = 15;
export function mayEditComment(createdAt: string, now: number = Date.now()): boolean {
  const at = Date.parse(createdAt);
  return Number.isFinite(at) && now - at < COMMENT_EDIT_MINUTES * 60 * 1000;
}

// ─── Reminders ─────────────────────────────────────────────────────────────────────────────────────
/** Hours since the last reminder when it is within 24 h (the «تذكير» button is blocked then), else null. */
export function reminderBlockedHours(lastRemindedAt: string | null, now: number = Date.now()): number | null {
  if (!lastRemindedAt) return null;
  const at = Date.parse(lastRemindedAt);
  if (!Number.isFinite(at)) return null;
  const hours = (now - at) / (60 * 60 * 1000);
  return hours < 24 ? Math.max(0, Math.floor(hours)) : null;
}

// ─── Bulk ──────────────────────────────────────────────────────────────────────────────────────────
/** The failed ids of a bulk result with their codes (the «details» list). */
export function bulkFailures(result: TaskBulkResult): Array<{ id: string; code: string }> {
  return result.items.filter((item) => !item.ok).map((item) => ({ id: item.id, code: item.code ?? 'UNKNOWN' }));
}

// ─── Money facts ───────────────────────────────────────────────────────────────────────────────────
/** Halalas → "5,000.00" (Western digits, the app default). */
export function formatAmount(halalas: number, locale: string): string {
  return new Intl.NumberFormat(locale === 'ar' ? 'ar-SA-u-nu-latn' : 'en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(halalas / 100);
}
