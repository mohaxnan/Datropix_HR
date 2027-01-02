import type { Schemas } from '@datropix/api-client';
import { daysBetween } from '@datropix/date-utils';
import { monthOf, monthRange, shiftMonth } from '@/modules/leave/leaveModel';
import { type PayGroup, hasLaterRun, hasOwnGroups } from '../payGroups/payGroupsModel';
import { mustRecalculate } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import type { MonthHealth } from './monthsContract';
import { stagesOf } from '../run/runPageModel';

// The payroll landing page (T-0278 S5): the pay groups in one month. Pure: no React, no client. What a row says comes
// from what the server sent; nothing is worked out that the server does not know.

/** Something is left to do for the run: until then no later month of its group can start. */
export const isUnfinished = (run: Pick<PayrollRun, 'status'>): boolean => run.status !== 'LOCKED' && run.status !== 'SKIPPED';

export interface GroupRow {
  group: PayGroup;
  /** The run of the month (a trial run holds the month too); null = none. */
  run: PayrollRun | null;
  /** The oldest earlier month of the group that is neither locked nor skipped: the server refuses this month until then. */
  unfinished: PayrollRun | null;
  /** The oldest month people of the group have no run for, as the server names it, and the later ones; `closed`: a later run stands in its way. */
  unrun: { month: string; closed: boolean; more: readonly string[] } | null;
  /** The months never run could not be read: an earlier one may be open, and the page cannot tell. */
  unknown: boolean;
  /** The group has a run of a later month: a run of this month would be refused. */
  later: boolean;
}

/** One row for a group and month. `runs` are all runs of the group. */
export function rowOf(group: PayGroup, runs: readonly PayrollRun[], month: string, unrun: readonly string[] = [], unknown = false): GroupRow {
  const [oldest, ...more] = unrun;
  const open = runs.filter((run) => run.month < month && !run.is_trial && isUnfinished(run)).sort((a, b) => a.month.localeCompare(b.month));
  return {
    group,
    run: runs.find((run) => run.month === month) ?? null,
    unfinished: open[0] ?? null,
    unrun: oldest ? { month: oldest, closed: hasLaterRun(runs, oldest), more } : null,
    unknown,
    later: hasLaterRun(runs, month),
  };
}

/** The groups as the page shows them. A group that is off is named only for a month it has a run of. */
export function rowsOf(groups: readonly PayGroup[], runs: readonly PayrollRun[], month: string, unrun: ReadonlyMap<string, readonly string[]> = new Map(), unknown: (group: PayGroup) => boolean = () => false): GroupRow[] {
  const byGroup = new Map<string, PayrollRun[]>();
  for (const run of runs) if (run.pay_group_id) byGroup.set(run.pay_group_id, [...(byGroup.get(run.pay_group_id) ?? []), run]);
  return groups
    .map((group) => rowOf(group, byGroup.get(group.id) ?? [], month, unrun.get(group.id), unknown(group)))
    .filter(({ group, run }) => group.active || run !== null);
}

/**
 * The months the group never ran are not here, not yet or not at all. Only where a legal entity has groups of its own:
 * nobody can be placed elsewhere.
 */
export const unrunUnread = (group: PayGroup, groups: readonly PayGroup[], unrun: ReadonlyMap<string, readonly string[]>): boolean =>
  group.active && hasOwnGroups(groups, group.legal_entity_id) && !unrun.has(group.id);

/** The rows under their legal entity, in the order the server gives them. */
export function byEntity(rows: readonly GroupRow[]): Array<{ entity: string; rows: GroupRow[] }> {
  const found = new Map<string, GroupRow[]>();
  for (const row of rows) found.set(row.group.legal_entity_id, [...(found.get(row.group.legal_entity_id) ?? []), row]);
  return [...found].map(([entity, own]) => ({ entity, rows: own }));
}

export type RowAlert = { kind: 'unfinished'; run: PayrollRun } | { kind: 'unrun'; month: string; closed: boolean; more: readonly string[] } | { kind: 'unknown' };

/** The earlier month in the way, the oldest first, or that it is not known whether there is one; nothing once the group has its run of the month. */
export function alertOf({ group, run, unfinished, unrun, unknown, later }: GroupRow, month: string): RowAlert | null {
  if (run) return null;
  const missed = unrun && (unrun.month < month || (unrun.month === month && later)) ? unrun : null;
  // With a later run the month cannot be started any more, finished or not.
  if (unfinished && !later && !(missed && missed.month < unfinished.month)) return { kind: 'unfinished', run: unfinished };
  if (missed) return { kind: 'unrun', ...missed };
  return unknown && group.active && !later ? { kind: 'unknown' } : null;
}

/**
 * May the run of this month be started? `blocked`: an earlier month comes first, the alert beside it says which.
 * `never`: a month to come, a group that is off, or a later month has its run already.
 */
export function startOf(row: GroupRow, month: string, today: string): 'open' | 'blocked' | 'never' | 'started' {
  if (row.run) return 'started';
  if (!row.group.active || row.later || month > monthOf(today)) return 'never';
  return alertOf(row, month) ? 'blocked' : 'open';
}

/** The word of the chip. */
export type RowStatus = 'none' | 'missing' | 'preparing' | 'review' | 'toPay' | 'confirmed' | 'locked' | 'skipped';

/** `later`: without a run the month was passed over, it does not wait to be started. */
export function statusOf(run: PayrollRun | null, later = false): RowStatus {
  if (!run) return later ? 'missing' : 'none';
  if (run.status === 'SKIPPED') return 'skipped';
  if (run.status === 'REVIEWED' || run.status === 'APPROVED') return 'review';
  if (run.status !== 'LOCKED') return 'preparing';
  const last = stagesOf(run).at(-1)!;
  // Locked without a payment to follow: nothing is claimed about it.
  return last.stage !== 'pay' ? 'locked' : last.state === 'done' ? 'confirmed' : 'toPay';
}

/** From this many days before the pay day on, a row says how many are left. */
const NEAR_DAYS = 3;

/**
 * How near the pay day of a month is that is not paid yet: days left (0 = today), or days over as a negative number;
 * null = nothing to say. A month without a run is late only when it has people to pay (q1084-3): an earlier month when
 * the server names it as never run, this month unless its group is known to have nobody.
 */
export function daysToPay(row: GroupRow, payDate: string | null, month: string, today: string, employees: number | null = null): number | null {
  const status = statusOf(row.run, row.later);
  if (!payDate || (status !== 'none' && status !== 'preparing' && status !== 'review' && status !== 'toPay')) return null;
  if (!row.run && (row.unknown || employees === 0 || (month < monthOf(today) && row.unrun?.month !== month))) return null;
  const left = daysBetween(today, payDate);
  return left > NEAR_DAYS ? null : left;
}

/** What the groups can be filtered by: the words of the chip, and an earlier month that is not finished. */
export const GROUP_STATES = ['late', 'none', 'preparing', 'review', 'confirmed', 'skipped', 'missing'] as const;
export type GroupState = (typeof GROUP_STATES)[number];

export function hasState(row: GroupRow, month: string, state: GroupState): boolean {
  if (state === 'late') {
    const kind = alertOf(row, month)?.kind;
    return kind === 'unfinished' || kind === 'unrun';
  }
  const status = statusOf(row.run, row.later);
  return state === (status === 'toPay' || status === 'locked' ? 'confirmed' : status);
}

/** `?state=` of the landing page; an unknown one is no filter. */
export const readGroupState = (search: string): GroupState | null => GROUP_STATES.find((state) => state === new URLSearchParams(search).get('state')) ?? null;

/**
 * Whether the row is late is not known: its months never run are still read, or could not be (`unread`). Every
 * other state comes from the runs alone, and those are all here or the page shows no rows.
 */
export const mayBeLate = (row: GroupRow, month: string, unread: boolean): boolean =>
  !row.run && unread && !hasState(row, month, 'late');

/**
 * The people of a group in the month: those the calculated run covers, else those it pays as the month overview counts
 * them. Null = nobody can say (a group that is off has no count without a calculation), or the month was skipped and
 * pays nobody.
 */
export const employeesOf = ({ group, run }: Pick<GroupRow, 'group' | 'run'>, people: ReadonlyMap<string, number> | null): number | null =>
  run?.status === 'SKIPPED' ? null : run?.calculated_at ? run.employee_count : (people?.get(group.id) ?? null);

/** The number is that of a calculation that has to be made again. */
export const isOldCount = ({ run }: Pick<GroupRow, 'run'>): boolean => !!run?.calculated_at && run.status !== 'SKIPPED' && mustRecalculate(run);

/** The people of several groups, and what the number leaves out or takes from an old calculation. */
export function employeesIn(rows: readonly GroupRow[], people: ReadonlyMap<string, number> | null) {
  const paying = rows.filter(({ run }) => run?.status !== 'SKIPPED');
  const missing = paying.filter((row) => employeesOf(row, people) === null);
  return {
    /** Null when no group has a known number. */
    count: paying.length > 0 && missing.length === paying.length ? null : paying.reduce((sum, row) => sum + (employeesOf(row, people) ?? 0), 0),
    missing,
    old: paying.filter(isOldCount).length,
    skipped: rows.length - paying.length,
  };
}

export interface StoredHealth {
  people: number;
  stopped: number;
  /** The oldest of the calculations. */
  at: string;
  /** Groups with somebody to pay and no calculation yet. */
  missing: PayGroup[];
  /** Groups with a trial calculation only: it pays nobody, so it is not in the numbers (q1141-1). */
  trial: PayGroup[];
  /** Groups whose run is locked or skipped: the server counts them no more (q1141-3). */
  closed: PayGroup[];
  /** Groups with an earlier month in the way: the month is not called good. */
  behind: number;
}

/** The salaries in order over the last calculation of every group; null when none has one that still matters. */
export function storedHealth(rows: readonly GroupRow[], health: ReadonlyMap<string, MonthHealth | null>, people: ReadonlyMap<string, number> | null, month: string): StoredHealth | null {
  const known = rows.flatMap(({ group, run }) => (run?.is_trial ? [] : health.get(group.id) ?? []));
  if (known.length === 0) return null;
  return {
    people: known.reduce((sum, one) => sum + one.people_count, 0),
    stopped: known.reduce((sum, one) => sum + one.stopped_count, 0),
    at: known.map((one) => one.calculated_at).sort()[0]!,
    trial: rows.filter(({ group, run }) => run?.is_trial && health.get(group.id)).map(({ group }) => group),
    closed: rows.filter(({ run }) => run && !run.is_trial && (run.status === 'LOCKED' || run.status === 'SKIPPED')).map(({ group }) => group),
    missing: rows.filter((row) => (!row.run || isUnfinished(row.run)) && !health.get(row.group.id) && (people?.get(row.group.id) ?? 0) > 0).map(({ group }) => group),
    behind: rows.filter(({ unrun, unfinished }) => unfinished || (unrun && unrun.month < month)).length,
  };
}

/** Whom the step to do now waits for: at most ten by name, `count` of them all. */
export interface StepPeople {
  /** The run it was said about; null = the month has none. */
  runId: string | null;
  people: Array<Schemas['EmployeeRef']>;
  count: number;
  /** The run waits for the decision of the reader himself. */
  decides?: boolean;
}

/** What the server says of the steps of a month for a group. */
export interface MonthSteps {
  runId: string | null;
  attendance: Schemas['PayrollMonthStepState'];
  /** The sheet is confirmed and no request that touches the month waits. */
  collected: boolean;
}

/** The steps of this very row; null when the server speaks of another run, or says nothing of the group. */
export function monthStepsOf(row: GroupRow, of: ReadonlyMap<string, MonthSteps>): MonthSteps | null {
  const found = of.get(row.group.id);
  return found && found.runId === (row.run?.id ?? null) ? found : null;
}

/** Whom the row waits for; null when nothing can be done in it now, or the server speaks of another run. */
export function stepPeopleOf(row: GroupRow, month: string, today: string, of: ReadonlyMap<string, StepPeople>): StepPeople | null {
  const found = of.get(row.group.id);
  if (!found || found.runId !== (row.run?.id ?? null)) return null;
  return row.run ? found : startOf(row, month, today) === 'open' ? found : null;
}

// --- the days ----------------------------------------------------------------------------------------

/** About six weeks: a period from cut-off to cut-off fits in, with what comes before and after it. */
export const TIMELINE_DAYS = 43;
/** Days shown before today. */
const BEFORE_TODAY = 21;
/** Days shown before the first of another month. */
const BEFORE_MONTH = 12;

const DAY_MS = 86_400_000;
const at = (date: string) => Date.parse(`${date}T00:00:00Z`);
const addDays = (date: string, days: number) => new Date(at(date) + days * DAY_MS).toISOString().slice(0, 10);

/** Three weeks before today and three after it; another month whole, with the days around it. */
export function daysOf(month: string, today: string): string[] {
  const first = monthOf(today) === month ? addDays(today, -BEFORE_TODAY) : addDays(monthRange(month).from, -BEFORE_MONTH);
  return Array.from({ length: TIMELINE_DAYS }, (_, index) => addDays(first, index));
}

/** The months over the days, each from its first to its last day shown, as grid lines. */
export function monthsOver(days: readonly string[]): Array<{ month: string; start: number; end: number }> {
  const found: Array<{ month: string; start: number; end: number }> = [];
  days.forEach((day, index) => {
    const last = found.at(-1);
    if (last?.month === monthOf(day)) last.end = index + 2;
    else found.push({ month: monthOf(day), start: index + 1, end: index + 2 });
  });
  return found;
}

/** Where the bar of a period stands in the days shown, as grid lines; `starts` / `ends`: that end is in sight. */
export function barOf(days: readonly string[], from: string, to: string): { start: number; end: number; starts: boolean; ends: boolean } {
  const first = Math.round((at(from) - at(days[0]!)) / DAY_MS);
  const last = Math.round((at(to) - at(days[0]!)) / DAY_MS);
  return {
    start: Math.min(Math.max(first, 0), days.length - 1) + 1,
    end: Math.min(Math.max(last, 0), days.length - 1) + 2,
    starts: first >= 0,
    ends: last < days.length,
  };
}

/** The days after a period, as far as they are shown; null = it reaches over the last one. */
export const daysAfter = (days: readonly string[], to: string): { from: string; to: string } | null => (to < days.at(-1)! ? { from: addDays(to, 1), to: addDays(days.at(-1)!, 1) } : null);

/** Friday and Saturday. */
export const isWeekend = (date: string): boolean => [5, 6].includes(new Date(at(date)).getUTCDay());

/** The days a run pays; without a run its month. */
export const periodOf = (run: PayrollRun | null, month: string): { from: string; to: string } =>
  run ? { from: run.period_start, to: run.period_end } : monthRange(month);

// --- the group's own page ------------------------------------------------------------------------------

/** The month to work on: the oldest one that is not finished, else this month (with or without its run). */
export function currentMonthOf(runs: readonly PayrollRun[], today: string): string {
  const months = runs.filter((run) => !run.is_trial && isUnfinished(run)).map((run) => run.month).sort();
  return months[0] ?? monthOf(today);
}

/**
 * The month that can be started once the one shown is finished: the one after this month, not further. Null while the
 * month of today itself has no run, or a later one has.
 */
export function nextStartOf({ group, run, later }: GroupRow, month: string, today: string): string | null {
  if (!group.active || later || month !== monthOf(today) || !run || run.is_trial || isUnfinished(run)) return null;
  return shiftMonth(month, 1);
}

export const RUN_STATES = ['all', 'preparing', 'review', 'confirmed', 'skipped'] as const;
export type RunState = (typeof RUN_STATES)[number];
/** `from` and `to` are months, both included; '' = no limit. */
export interface RunsFilter {
  state: RunState;
  from: string;
  to: string;
}
export const NO_FILTER: RunsFilter = { state: 'all', from: '', to: '' };

/** By the word of the chip: whatever is locked is "confirmed", paid or not. */
export const filterRuns = (runs: readonly PayrollRun[], { state, from, to }: RunsFilter): PayrollRun[] =>
  [...runs]
    .filter((run) => {
      const status = statusOf(run);
      const word = status === 'toPay' || status === 'locked' ? 'confirmed' : status;
      return (state === 'all' || word === state) && (!from || run.month >= from) && (!to || run.month <= to);
    })
    .sort((a, b) => b.month.localeCompare(a.month));

export const RUNS_PER_PAGE = 10;

// --- "remind me later" ------------------------------------------------------------------------------------

const laterKey = (who: string) => `datropix.payroll.status-later.${who}`;

/** Until the end of this day; nothing is remembered for nobody in particular, or when storage is blocked. */
export function isPutOff(who: string | null, today: string): boolean {
  try {
    return who !== null && window.localStorage.getItem(laterKey(who)) === today;
  } catch {
    return false;
  }
}

export function putOff(who: string | null, today: string | null): void {
  if (!who) return;
  try {
    if (today) window.localStorage.setItem(laterKey(who), today);
    else window.localStorage.removeItem(laterKey(who));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}

/** The month after or before, and whether it may be shown: up to this month, or the latest one that has a run. */
export function monthSteps(month: string, runs: readonly Pick<PayrollRun, 'month'>[], today: string): { last: string; next: string | null; previous: string } {
  const last = runs.reduce((latest, run) => (run.month > latest ? run.month : latest), monthOf(today));
  const next = shiftMonth(month, 1);
  return { last, next: next <= last ? next : null, previous: shiftMonth(month, -1) };
}
