import type { ApiClient, Schemas } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { useTodayCivilDate } from '@/lib/date';
import { monthOf } from '@/modules/leave/leaveModel';
import { readAllPages } from '@/lib/apiPages';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import type { PayGroup } from '../payGroups/payGroupsModel';
import type { PayWindow } from '../payGroups/cutoffModel';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import type { MonthSteps, StepPeople } from './landingModel';
import type { MonthHealth } from './monthsContract';

// Everything the landing page and the page of a group read, in one place. The month overview of the server leaves
// out a group that is off but has a run in the month, and a later run, so the rows still come from all groups and all runs (q965-1).

/** Every run: one that is not read would look like a group without a run, to be made twice. */
export const readAllRuns = (client: ApiClient, query: { pay_group_id?: string; legal_entity_id?: string } = {}): Promise<ClientResult<PayrollRun[]>> =>
  readAllPages((cursor) => payrollApi.listRuns(client, { ...query, limit: PAYROLL_MAX_PAGE, cursor }));

export interface LandingData {
  groups: PayGroup[];
  runs: PayrollRun[];
}

/** The pay groups and all their runs; with `groupId` the runs of that group only. Fails as a whole. */
export function useLandingData(groupId?: string) {
  const client = useApiClient();
  return useApiLoad<LandingData>(async () => {
    const [groups, runs] = await Promise.all([payGroupsApi.list(client), readAllRuns(client, { pay_group_id: groupId })]);
    if (!groups.response.ok || !groups.data) return { error: groups.error, response: groups.response };
    if (!runs.data) return { error: runs.error, response: runs.response };
    return { data: { groups: groups.data.items, runs: runs.data }, response: runs.response };
  }, [client, groupId]);
}

const NO_DATES: ReadonlyMap<string, string> = new Map();
const NO_GROUP_IDS: ReadonlySet<string> = new Set();
const NO_MONTHS: ReadonlyMap<string, readonly string[]> = new Map();
const NO_STEP_PEOPLE: ReadonlyMap<string, StepPeople> = new Map();
const NO_STEPS: ReadonlyMap<string, MonthSteps> = new Map();
const NO_HEALTH: ReadonlyMap<string, MonthHealth | null> = new Map();

type OverviewGroup = Schemas['PayrollMonthOverview']['items'][number];

interface GroupsOfMonth {
  month: string;
  /** How many people each group pays; a group the server has no number for is left out. */
  people: ReadonlyMap<string, number>;
  /** The day each group pays. */
  payDates: ReadonlyMap<string, string>;
  /** Groups whose run pays people whose attendance sheet is still not confirmed (T-0288). */
  withoutSheet: ReadonlySet<string>;
  /**
   * The months each group never ran though somebody is placed in it, the oldest first, up to this month: a later one is not due
   * (q1133-4). Empty is not "no month is missing": a month in which nobody was placed is not named (q1133-1). And somebody placed
   * may have left since, so it is not "somebody was not paid" either (q1133-3). A group that is not here was not said anything of.
   */
  unrun: ReadonlyMap<string, readonly string[]>;
  /** Whom the step to do now waits for. */
  stepPeople: ReadonlyMap<string, StepPeople>;
  steps: ReadonlyMap<string, MonthSteps>;
  /** The salaries of the last calculation that are in order; null = there is none, or nothing is left to look at. */
  health: ReadonlyMap<string, MonthHealth | null>;
}

const mapOf = <T>(items: readonly OverviewGroup[], of: (item: OverviewGroup) => T | null | undefined): ReadonlyMap<string, T> =>
  new Map(items.flatMap((item) => {
    const value = of(item);
    return value === null || value === undefined ? [] : [[item.pay_group_id, value] as const];
  }));

function stepsIn({ steps = [], run }: OverviewGroup): MonthSteps | null {
  const stateOf = (code: Schemas['PayrollMonthStepCode']) => steps.find(({ step }) => step === code)?.state;
  const attendance = stateOf('ATTENDANCE');
  return attendance ? { runId: run?.id ?? null, attendance, collected: attendance === 'DONE' && stateOf('REQUESTS') === 'DONE' } : null;
}

function waitingIn({ steps = [], run }: OverviewGroup): StepPeople | null {
  const now = steps.find((step) => step.state === 'NOW');
  return now && now.waits_for.length > 0 ? { runId: run?.id ?? null, people: now.waits_for, count: now.waits_for_count, decides: now.step === 'APPROVE' && now.waits_for_you } : null;
}

/** What the server says of every pay group that is on in the month, with one question (T-0280). */
export function useGroupPeople(month: string) {
  const client = useApiClient();
  const thisMonth = monthOf(useTodayCivilDate());
  const { state, reload } = useApiLoad<GroupsOfMonth>(async () => {
    const answer = await payrollApi.monthOverview(client, { month });
    if (!answer.response.ok || !answer.data) return { error: answer.error, response: answer.response };
    const items: readonly OverviewGroup[] = answer.data.items;
    return {
      data: {
        month,
        people: mapOf(items, (item) => item.people_count),
        payDates: mapOf(items, (item) => item.pay_date),
        withoutSheet: new Set(items.flatMap((item) => (item.attendance_unconfirmed ? [item.pay_group_id] : []))),
        unrun: mapOf(items, (item) => item.unrun_months?.filter((one) => one <= thisMonth)),
        stepPeople: mapOf(items, waitingIn),
        steps: mapOf(items, stepsIn),
        health: new Map(items.flatMap((item) => (item.health === undefined ? [] : [[item.pay_group_id, item.health] as const]))),
      },
      response: answer.response,
    };
  }, [client, month, thisMonth]);
  const known = state.status === 'ready' && state.data.month === month ? state.data : null;
  const failed = state.status === 'failed';
  return {
    people: known?.people ?? null,
    payDates: known?.payDates ?? NO_DATES,
    withoutSheet: known?.withoutSheet ?? NO_GROUP_IDS,
    unrun: known?.unrun ?? NO_MONTHS,
    stepPeople: known?.stepPeople ?? NO_STEP_PEOPLE,
    steps: known?.steps ?? NO_STEPS,
    health: known?.health ?? NO_HEALTH,
    failed,
    /** The answer is not here yet: whether an earlier month comes first is not known. */
    loading: !known && !failed,
    reload,
  };
}

interface ComingWindows {
  windows: ReadonlyMap<string, PayWindow>;
  /** The groups whose settings could not be read; not those the reader may not read. */
  failed: readonly string[];
}
const NO_WINDOWS: ComingWindows = { windows: new Map(), failed: [] };

/**
 * The days whose attendance the run of this month will count, of each group that has no run of it yet (T-0278). The server names them
 * for the month a group runs next only, in the settings of each group; of another month nothing is said. A group whose runs take no
 * attendance, by its own choice or by that of the company, has none (q1177-1).
 */
export function useComingWindows(groupIds: readonly string[], month: string, /** Another value reads them again. */ turn: unknown): ComingWindows & { reload: () => void } {
  const client = useApiClient();
  const asked = groupIds.join();
  const { state, reload } = useApiLoad<ComingWindows>(async () => {
    const answers = await Promise.all(asked.split(',').filter(Boolean).map(async (id) => ({ id, answer: await callApi(() => payGroupsApi.settings(client, id)) })));
    const windows = new Map<string, PayWindow>();
    const failed: string[] = [];
    for (const { id, answer } of answers) {
      if (!answer.ok) {
        if (answer.failure.kind !== 'denied') failed.push(id);
        continue;
      }
      const { next_window: next, attendance_source: own, company_attendance_source: company } = answer.data;
      if (next?.month === month && (own ?? company) !== 'NONE') windows.set(id, next);
    }
    return { data: { windows, failed }, response: new Response() };
  }, [client, asked, month, turn]);
  return { ...(state.status === 'ready' ? state.data : NO_WINDOWS), reload };
}
