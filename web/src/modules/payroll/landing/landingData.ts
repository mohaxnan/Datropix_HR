import type { ApiClient, Schemas } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { readAllPages } from '@/lib/apiPages';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import { type PayGroup, type PayGroupUnrunMonth, hasOwnGroups, unrunGroupsOf } from '../payGroups/payGroupsModel';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import type { MonthSteps, StepPeople } from './landingModel';
import { PERMISSION, usePermissions } from '@/lib/permissions';

// Everything the landing page and the page of a group read, in one place. The month overview of the server gives the
// figures only: it leaves out a group that is off but has a run in the month, a later run and a month never run, so the
// rows still come from all groups and all runs (q965-1).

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

/** How many people each group pays in the month and on which day, by group; known without a run. `withoutSheet`: its run pays people whose attendance sheet is still not confirmed (T-0288). Only groups that are on, and not where the server does not say the number (q1048-3). Never of another month. */
export function useGroupPeople(month: string) {
  const client = useApiClient();
  const { state, reload } = useApiLoad<{ month: string; people: ReadonlyMap<string, number>; payDates: ReadonlyMap<string, string>; withoutSheet: ReadonlySet<string> }>(async () => {
    const answer = await payrollApi.monthOverview(client, { month });
    if (!answer.response.ok || !answer.data) return { error: answer.error, response: answer.response };
    return { data: { month, people: new Map(answer.data.items.flatMap((item) => (item.people_count === null ? [] : [[item.pay_group_id, item.people_count] as const]))), payDates: new Map(answer.data.items.flatMap((item) => (item.pay_date ? [[item.pay_group_id, item.pay_date] as const] : []))), withoutSheet: new Set(answer.data.items.flatMap((item) => (item.attendance_unconfirmed ? [item.pay_group_id] : []))) }, response: answer.response };
  }, [client, month]);
  const known = state.status === 'ready' && state.data.month === month ? state.data : null;
  return { people: known?.people ?? null, payDates: known?.payDates ?? NO_DATES, withoutSheet: known?.withoutSheet ?? NO_GROUP_IDS, failed: state.status === 'failed', reload };
}

type MonthState = Schemas['PayrollMonthState'];

/** `failed`: the legal entities whose answer could not be read. */
interface MonthStates {
  /** The question answered: an answer to another one is not shown. */
  key: string;
  states: MonthState[];
  failed: string[];
}

const NONE: Omit<MonthStates, 'key'> = { states: [], failed: [] };
const AT_ONCE = 6;

/** Where the month stands in each legal entity; a few are asked at a time. */
function useMonthStates(entities: readonly string[], month: string) {
  const client = useApiClient();
  const key = `${month} ${entities.join(' ')}`;
  const { state, reload } = useApiLoad<MonthStates>(async () => {
    const found: MonthStates = { key, states: [], failed: [] };
    for (let from = 0; from < entities.length; from += AT_ONCE) {
      const asked = entities.slice(from, from + AT_ONCE);
      const answers = await Promise.all(asked.map((id) => callApi(() => payrollApi.monthState(client, { legal_entity_id: id, month }))));
      answers.forEach((answer, index) => {
        if (answer.ok) found.states.push(answer.data);
        else found.failed.push(asked[index]!);
      });
    }
    return { data: found, response: new Response() };
  }, [client, key]);
  const answer = state.status === 'ready' && state.data.key === key ? state.data : null;
  return { states: (answer ?? NONE).states, failed: (answer ?? NONE).failed, loading: !answer && entities.length > 0, reload };
}

const NO_GROUPS: readonly PayGroup[] = [];

/** `months/state` is of a whole legal entity: the server refuses it to a role in a pay group, so it is not asked for. */
const useMonthReader = () => usePermissions().can(PERMISSION.payrollRunRead);

const entitiesOf = (groups: readonly PayGroup[]) => [...new Set(groups.map((group) => group.legal_entity_id))];

interface UnrunMonths {
  months: PayGroupUnrunMonth[];
  failed: string[];
  /** The legal entities whose answer is not here, not yet or not at all. */
  unread: string[];
  /** The answer is not here yet: whether an earlier month comes first is not known. */
  loading: boolean;
  /** The month of the legal entities asked. */
  states: MonthState[];
  reload: () => void;
}

/**
 * The groups with people in a month they never ran, up to `month`. Asked only where a legal entity has groups of its own:
 * nobody can be placed elsewhere. An answer that cannot be read is named, never taken for "no such month".
 */
export function useUnrunMonths(all: readonly PayGroup[], month: string): UnrunMonths {
  const groups = useMonthReader() ? all : NO_GROUPS;
  const asked = entitiesOf(groups).filter((id) => hasOwnGroups(groups, id));
  const read = useMonthStates(asked, month);
  return { ...read, unread: read.loading ? asked : read.failed, months: read.states.flatMap(unrunGroupsOf) };
}

/**
 * Whom the step to do now waits for, by group. The server says it for the default group of a legal entity only
 * (`months/state`). `known` were read already. An answer that cannot be read leaves the person of the step out.
 */
export function useStepPeople(all: readonly PayGroup[], month: string, known: readonly MonthState[]) {
  const groups = useMonthReader() ? all : NO_GROUPS;
  const { states, reload } = useMonthStates(entitiesOf(groups).filter((id) => !hasOwnGroups(groups, id)), month);
  const byGroup = new Map<string, StepPeople>();
  const steps = new Map<string, MonthSteps>();
  for (const state of [...known, ...states]) {
    const group = groups.find((item) => item.is_default && item.legal_entity_id === state.legal_entity_id);
    const now = state.steps.find((step) => step.state === 'NOW');
    const stateOf = (code: Schemas['PayrollMonthStepCode']) => state.steps.find(({ step }) => step === code)?.state;
    const attendance = stateOf('ATTENDANCE');
    if (group && state.month === month && attendance) steps.set(group.id, { runId: state.run?.id ?? null, attendance, collected: attendance === 'DONE' && stateOf('REQUESTS') === 'DONE' });
    if (group && state.month === month && now && now.waits_for.length > 0) byGroup.set(group.id, { runId: state.run?.id ?? null, people: now.waits_for, count: now.waits_for_count, decides: now.step === 'APPROVE' && now.waits_for_you });
  }
  return { of: byGroup as ReadonlyMap<string, StepPeople>, steps: steps as ReadonlyMap<string, MonthSteps>, reload };
}
