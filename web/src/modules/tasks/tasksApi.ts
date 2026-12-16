import type { ApiClient, Schemas } from '@datropix/api-client';
import type {
  NewTaskInput,
  TaskBulkInput,
  TaskDoneInput,
  TaskPriority,
  TaskProofMode,
  TaskRecordType,
  TaskSource,
  TaskState,
  TaskUpdateInput,
  TaskView,
} from './tasksTypes';

/** Query of `GET /v1/tasks` (contract `listTasks`). */
export interface TaskListQuery {
  view?: TaskView;
  state?: TaskState;
  include_closed?: boolean;
  source?: TaskSource;
  priority?: TaskPriority;
  due?: 'OVERDUE' | 'TODAY' | 'THIS_WEEK' | 'NONE';
  due_from?: string;
  due_to?: string;
  assignee_membership_id?: string;
  pool_only?: boolean;
  subject_employee_id?: string;
  legal_entity_id?: string;
  proof_mode?: TaskProofMode;
  record_type?: TaskRecordType;
  record_id?: string;
  q?: string;
  limit?: number;
  cursor?: string;
}

/** Actions of spec 11 §3.2 that take only `{ reason?, version? }`. */
export type SimpleAction = 'take' | 'start' | 'wait' | 'done' | 'reopen' | 'cancel' | 'close-unproven' | 'remind';

const id = (task_id: string) => ({ params: { path: { task_id } } });

/** Every tasks call of W1 — the generated client only (contract-first, T-0148 A1). */
export const tasksApi = {
  list: (client: ApiClient, query: TaskListQuery) => client.GET('/v1/tasks', { params: { query } }),
  summary: (client: ApiClient) => client.GET('/v1/tasks/summary'),
  get: (client: ApiClient, taskId: string) => client.GET('/v1/tasks/{task_id}', id(taskId)),
  create: (client: ApiClient, body: NewTaskInput) => client.POST('/v1/tasks', { body }),
  update: (client: ApiClient, taskId: string, body: TaskUpdateInput) =>
    client.PATCH('/v1/tasks/{task_id}', { ...id(taskId), body }),
  action: (client: ApiClient, taskId: string, action: SimpleAction, body: { reason?: string | null; version?: number | null }) => {
    const options = { ...id(taskId), body };
    switch (action) {
      case 'take':
        return client.POST('/v1/tasks/{task_id}/take', options);
      case 'start':
        return client.POST('/v1/tasks/{task_id}/start', options);
      case 'wait':
        return client.POST('/v1/tasks/{task_id}/wait', options);
      case 'done':
        return client.POST('/v1/tasks/{task_id}/done', options);
      case 'reopen':
        return client.POST('/v1/tasks/{task_id}/reopen', options);
      case 'cancel':
        return client.POST('/v1/tasks/{task_id}/cancel', options);
      case 'close-unproven':
        return client.POST('/v1/tasks/{task_id}/close-unproven', options);
      default:
        return client.POST('/v1/tasks/{task_id}/remind', options);
    }
  },
  /** Closing with the answers the task asks for (T-0199). */
  close: (client: ApiClient, taskId: string, body: { version: number; result: Record<string, unknown> }) =>
    // The generated type of a free object is `Record<string, never>`.
    client.POST('/v1/tasks/{task_id}/done', { ...id(taskId), body: body as TaskDoneInput }),
  reassign: (
    client: ApiClient,
    taskId: string,
    body: { assignee_membership_id?: string | null; pool_role_id?: string | null; reason?: string | null; version?: number | null },
  ) => client.POST('/v1/tasks/{task_id}/reassign', { ...id(taskId), body }),
  replaceChecklist: (client: ApiClient, taskId: string, items: Array<{ id?: string | null; text: string }>) =>
    client.PUT('/v1/tasks/{task_id}/checklist', { ...id(taskId), body: { items } }),
  tick: (client: ApiClient, taskId: string, itemId: string, done: boolean) =>
    client.PATCH('/v1/tasks/{task_id}/checklist/{item_id}', {
      params: { path: { task_id: taskId, item_id: itemId } },
      body: { done },
    }),
  comments: (client: ApiClient, taskId: string, cursor?: string) =>
    client.GET('/v1/tasks/{task_id}/comments', { params: { path: { task_id: taskId }, query: { cursor, limit: 50 } } }),
  addComment: (client: ApiClient, taskId: string, body: string, mentions: string[]) =>
    client.POST('/v1/tasks/{task_id}/comments', { ...id(taskId), body: { body, mentions } }),
  editComment: (client: ApiClient, taskId: string, commentId: string, body: string) =>
    client.PATCH('/v1/tasks/{task_id}/comments/{comment_id}', {
      params: { path: { task_id: taskId, comment_id: commentId } },
      body: { body },
    }),
  deleteComment: (client: ApiClient, taskId: string, commentId: string) =>
    client.DELETE('/v1/tasks/{task_id}/comments/{comment_id}', {
      params: { path: { task_id: taskId, comment_id: commentId } },
    }),
  events: (client: ApiClient, taskId: string, cursor?: string) =>
    client.GET('/v1/tasks/{task_id}/events', { params: { path: { task_id: taskId }, query: { cursor, limit: 100 } } }),
  bulk: (client: ApiClient, body: TaskBulkInput) => client.POST('/v1/tasks/bulk', { body }),
  stopSeries: (client: ApiClient, seriesId: string) =>
    client.POST('/v1/task-series/{series_id}/stop', { params: { path: { series_id: seriesId } } }),
  /** With a type code: only the rules that act on an approved request of that type. */
  rules: (client: ApiClient, typeCode?: string) => client.GET('/v1/task-rules', { params: { query: { request_type_code: typeCode } } }),
  createRule: (client: ApiClient, body: Schemas['TaskRuleInput']) => client.POST('/v1/task-rules', { body }),
  updateRule: (client: ApiClient, ruleId: string, body: Schemas['TaskRuleInput']) =>
    client.PUT('/v1/task-rules/{rule_id}', { params: { path: { rule_id: ruleId } }, body }),
  /** How many of the tasks a request opened are done: for its requester, its approvers and the rules' managers (else 403). */
  progress: (client: ApiClient, requestId: string) => client.GET('/v1/task-progress', { params: { query: { request_id: requestId } } }),
  /** What the rules did and why; needs `tasks.rule.manage`. */
  ruleRuns: (client: ApiClient, query: { rule_id?: string; source_ref?: string; limit?: number; cursor?: string }) =>
    client.GET('/v1/task-rule-runs', { params: { query } }),
  templates: (client: ApiClient) => client.GET('/v1/task-templates'),
  /** Whom the caller may give a task to (D6) — people by name and, when allowed, role pools (G1). */
  assignees: (client: ApiClient, q?: string) => client.GET('/v1/tasks/assignees', { params: { query: { q } } }),
};
