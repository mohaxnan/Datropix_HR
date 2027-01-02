import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ApiFailure, ClientResult } from '@/lib/apiResult';
import { DETAILS_MAX, DUE_MAX, NAME_MAX } from '../admin/ruleModel';

export type CompanyTask = Schemas['CompanyTask'];
export type CompanyTaskInput = Schemas['CompanyTaskInput'];
export type CompanyTaskModule = Schemas['CompanyTaskModule'];
export type CompanyTaskUse = Schemas['CompanyTaskUse'];
export type ChainTasks = Schemas['ChainTasks'];
export type TaskDoer = Schemas['TaskDoer'];
export type UpcomingTask = Schemas['UpcomingTask'];

export const COMPANY_TASKS_PATH = '/tasks/company';

/** In the order of the server's codes, the general group last: a new company looks for its area first. */
export const MODULES: readonly CompanyTaskModule[] = [
  'CUSTODY',
  'OFFBOARDING',
  'VISAS',
  'TICKETS',
  'LOANS',
  'EXPENSES',
  'LETTERS',
  'DISCIPLINE',
  'TRIPS',
  'PAYROLL',
  'LEAVE',
  'ATTENDANCE',
  'INSURANCE',
  'GENERAL',
];

/** A path holds at most so many tasks (`setChainTasks`). */
export const PATH_MAX = 20;
export const DEFAULT_DAYS = 3;
const NAME_MIN = 3;

const ofTask = (task_id: string) => ({ params: { path: { task_id } } });

export const companyTasksApi = {
  list: (client: ApiClient) => client.GET('/v1/company-tasks'),
  create: (client: ApiClient, body: CompanyTaskInput) => client.POST('/v1/company-tasks', { body }),
  update: (client: ApiClient, id: string, body: CompanyTaskInput) => client.PUT('/v1/company-tasks/{task_id}', { ...ofTask(id), body }),
  setActive: (client: ApiClient, { id, version }: CompanyTask, active: boolean) =>
    client.POST('/v1/company-tasks/{task_id}/active', { ...ofTask(id), body: { active, version } }),
  remove: async (client: ApiClient, { id, version }: CompanyTask): Promise<ClientResult<true>> => {
    const { error, response } = await client.DELETE('/v1/company-tasks/{task_id}', { params: { path: { task_id: id }, query: { version } } });
    // A 204 has no body: `callApi` needs `data` to count it a success.
    return response.ok ? { data: true, response } : { error, response };
  },
  ofType: (client: ApiClient, request_type_id: string) =>
    client.GET('/v1/approvals/request-types/{request_type_id}/chain-tasks', { params: { path: { request_type_id } } }),
  setOfPath: (client: ApiClient, chain_id: string, task_ids: string[], version: number) =>
    client.PUT('/v1/approvals/chains/{chain_id}/tasks', { params: { path: { chain_id } }, body: { task_ids, version } }),
  afterApproval: (client: ApiClient, request_id: string) =>
    client.GET('/v1/approvals/requests/{request_id}/tasks-after-approval', { params: { path: { request_id } } }),
};

/** Who does a task, as the form holds it. */
export interface DoerDraft {
  /** NONE = nobody yet; the task then goes to whoever stands in. */
  kind: 'NONE' | 'PERSON' | 'ROLE';
  person: string;
  role: string;
}

export interface TaskDraft {
  module: CompanyTaskModule;
  nameAr: string;
  nameEn: string;
  details: string;
  days: string;
  doer: DoerDraft;
}

/** By the field names of the contract. */
export type Errors = Partial<Record<string, string>>;

/** Nobody was named yet: another thing than somebody who has left, who keeps his name. */
export const isUnassigned = ({ kind, person }: TaskDoer): boolean => kind === 'PERSON' && person === null;

export const doerDraft = (doer?: TaskDoer): DoerDraft => ({
  kind: !doer || isUnassigned(doer) ? 'NONE' : doer.kind === 'ROLE' ? 'ROLE' : 'PERSON',
  person: doer?.person?.membership_id ?? '',
  role: doer?.role?.id ?? '',
});

export const draftOf = (task: CompanyTask | null, module: CompanyTaskModule): TaskDraft => ({
  module: task?.module ?? module,
  nameAr: task?.name_ar ?? '',
  nameEn: task?.name_en ?? '',
  details: task?.details ?? '',
  days: String(task?.due_days ?? DEFAULT_DAYS),
  doer: doerDraft(task?.assignee),
});

export function doerErrors({ kind, person, role }: DoerDraft): Errors {
  if (kind === 'NONE') return {};
  if (kind === 'PERSON') return person.trim() ? {} : { 'assignee.membership_id': 'REQUIRED' };
  return role ? {} : { 'assignee.role_id': 'REQUIRED' };
}

export function draftErrors(draft: TaskDraft): Errors {
  const errors = doerErrors(draft.doer);
  for (const [field, value] of [
    ['name_en', draft.nameEn],
    ['name_ar', draft.nameAr],
  ] as const) {
    const length = [...value.trim()].length;
    if (length === 0) errors[field] = 'REQUIRED';
    else if (length < NAME_MIN) errors[field] = 'TOO_SHORT';
    else if (length > NAME_MAX) errors[field] = 'TOO_LONG';
  }
  if ([...draft.details.trim()].length > DETAILS_MAX) errors.details = 'TOO_LONG';
  const days = draft.days.trim();
  if (!/^\d{1,3}$/.test(days) || Number(days) > DUE_MAX) errors.due_days = days ? 'OUT_OF_RANGE' : 'REQUIRED';
  return errors;
}

const specOf = ({ kind, person, role }: DoerDraft): CompanyTaskInput['assignee'] =>
  kind === 'NONE' ? null : kind === 'ROLE' ? { kind, role_id: role } : { kind, membership_id: person.trim() };

export const inputOf = (draft: TaskDraft, task: CompanyTask | null): CompanyTaskInput => ({
  module: draft.module,
  name_ar: draft.nameAr.trim(),
  name_en: draft.nameEn.trim(),
  details: draft.details.trim() || null,
  due_days: Number(draft.days),
  assignee: specOf(draft.doer),
  ...(task ? { version: task.version } : {}),
});

/** The task as it is, done by somebody else. */
export const withDoer = (task: CompanyTask, doer: DoerDraft): CompanyTaskInput => inputOf({ ...draftOf(task, task.module), doer }, task);

const refusedFor = (reason: string) => (failure: ApiFailure): boolean => failure.details.some(({ field, code }) => field === 'task' && code === reason);
export const isInUse = refusedFor('IN_USE');
/** Requests still wait on a removed path that opens the task: no path names it any more, but it cannot be deleted yet. */
export const isAwaited = refusedFor('WAITING_REQUESTS');

/** A task that was picked is not on the company's list any more. */
export const isGone = (failure: ApiFailure): boolean => failure.details.some(({ field, code }) => field.startsWith('task_ids[') && code === 'NOT_FOUND');

/** The groups that have tasks, each with its own. */
export function groupsOf(tasks: readonly CompanyTask[]): { module: CompanyTaskModule; tasks: CompanyTask[] }[] {
  // A group this version does not know yet still has its tasks on the page.
  const modules = [...new Set([...MODULES, ...tasks.map((task) => task.module)])];
  return modules.map((module) => ({ module, tasks: tasks.filter((task) => task.module === module) })).filter((group) => group.tasks.length > 0);
}

/** What the side list shows: a group, or one task the company made itself. */
export type Shown = { module: CompanyTaskModule } | { task: string };

export const shownKey = (shown: Shown): string => ('module' in shown ? `m:${shown.module}` : `t:${shown.task}`);

/** The asked one while it is there; else the first group. */
export function shownNow(asked: Shown | null, tasks: readonly CompanyTask[]): Shown | null {
  const found = asked && tasks.some((task) => ('module' in asked ? task.module === asked.module : task.id === asked.task));
  if (found) return asked;
  const first = groupsOf(tasks)[0];
  return first ? { module: first.module } : null;
}
