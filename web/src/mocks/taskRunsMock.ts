import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ApprovalsDb, MockRequest } from './approvalsHandlers';
import type { TaskRulesDb } from './taskRulesMock';
import { type TasksDb, addOpenedTask } from './tasksHandlers';

type Line = Schemas['TaskRuleLine'];
type Step = Schemas['TaskRuleStep'];
type Run = Schemas['TaskRuleRun'];
type Task = Schemas['Task'];

/** A rule's plan for one approved request, as the server keeps it. */
export interface MockRun {
  id: string;
  rule: Schemas['TaskRuleRef'];
  event_code: string;
  source_ref: string;
  created_at: string;
  /** Null for a run that is not about a request (an exit case, T-0258): its steps are decided when it starts. */
  request: MockRequest | null;
  lines: Line[];
  decided: Map<number, { outcome: Step['outcome']; task: Task | null; at: string }>;
}

type Leaf = { field: string; op: string; value?: unknown };

/** The operators the demo needs; dates are not compared here. */
function holds(condition: unknown, values: (path: string) => unknown): boolean {
  if (!condition) return true;
  const { all, any } = condition as { all?: unknown[]; any?: unknown[] };
  if (all) return all.every((part) => holds(part, values));
  if (any) return any.some((part) => holds(part, values));
  const { field, op, value } = condition as Leaf;
  const actual = values(field);
  const missing = actual === undefined || actual === null;
  if (op === 'is_set') return !missing;
  if (op === 'is_not_set') return missing;
  if (missing) return false;
  switch (op) {
    case 'eq':
      return actual === value;
    case 'ne':
      return actual !== value;
    case 'in':
      return (value as unknown[]).includes(actual);
    case 'not_in':
      return !(value as unknown[]).includes(actual);
    case 'gt':
      return Number(actual) > Number(value);
    case 'gte':
      return Number(actual) >= Number(value);
    case 'lt':
      return Number(actual) < Number(value);
    default:
      return Number(actual) <= Number(value);
  }
}

function decide(run: MockRun, rules: TaskRulesDb, tasks: TasksDb, after: number | null): void {
  run.lines.forEach((line, index) => {
    if ((line.after?.line ?? null) !== after || run.decided.has(index)) return;
    const before = after === null ? null : (run.decided.get(after)?.task ?? null);
    const values = (path: string) => {
      const [root, key] = path.split('.') as [string, string];
      const from = root === 'result' ? before?.result : root === 'request' ? run.request?.facts : null;
      return (from as Record<string, unknown> | null | undefined)?.[key];
    };
    const at = new Date().toISOString();
    if (!holds(line.condition, values)) {
      run.decided.set(index, { outcome: 'CONDITION_FALSE', task: null, at });
      return;
    }
    const template = rules.templates.find((item) => item.id === line.template_id);
    const task = addOpenedTask(tasks, {
      title: (line.title ?? template?.title_pattern ?? '').replaceAll('{employee}', run.request?.subject?.full_name_ar ?? '').trim(),
      requestId: run.request?.id ?? run.source_ref,
      subject: run.request?.subject ?? null,
      byRole: line.assignee.kind === 'ROLE',
      dueDays: line.due.days,
      rule: run.rule,
      asks: line.result_fields?.length ? line.result_fields : template?.result_fields,
    });
    if (before?.result && before.closed_at) {
      task.previous_results = [
        {
          task_id: before.id,
          number: before.number,
          title: before.title,
          closed_by: before.closed_by,
          closed_at: before.closed_at,
          result_fields: before.result_fields ?? [],
          result: before.result,
        },
      ];
    }
    // The mock's one person sends the requests it shows, so that is who is told.
    if (line.result_to?.some((who) => who.kind === 'REQUESTER')) tasks.toldMe.add(task.id);
    run.decided.set(index, { outcome: 'OPENED', task, at });
  });
}

/** Demo only: an approval starts the rules that match it, and closing a task opens what comes after it. */
export function linkTaskRules(rules: TaskRulesDb, tasks: TasksDb, approvals: ApprovalsDb): void {
  const before = approvals.onClosed;
  approvals.onClosed = (request) => {
    before?.(request);
    if (request.status !== 'APPROVED') return;
    for (const rule of rules.rules) {
      const codes = rule.condition?.request_type_codes ?? [];
      if (!rule.enabled || rule.event_code !== 'REQUEST_APPROVED' || (codes.length > 0 && !codes.includes(request.request_type_code))) continue;
      const run: MockRun = {
        id: `7d100000-0000-4000-8000-${String(rules.runs.length + 1).padStart(12, '0')}`,
        rule: { id: rule.id, name_ar: rule.name_ar, name_en: rule.name_en },
        event_code: rule.event_code,
        source_ref: request.id,
        created_at: new Date().toISOString(),
        request,
        lines: structuredClone(rule.lines),
        decided: new Map(),
      };
      rules.runs.unshift(run);
      decide(run, rules, tasks, null);
    }
  };
  tasks.onDone = (task) => {
    for (const run of rules.runs) {
      for (const [index, step] of [...run.decided]) if (step.task?.id === task.id) decide(run, rules, tasks, index);
    }
  };
}

function shown(run: MockRun): Run {
  const steps: Step[] = [];
  run.lines.forEach((line, index) => {
    const decided = run.decided.get(index);
    const after = line.after?.line ?? null;
    const before = after === null ? null : steps[after];
    const mayOpen = before?.outcome === 'WAITING' || (before?.outcome === 'OPENED' && before.task_state !== 'CANCELLED');
    steps.push({
      line: index,
      after_line: after,
      title: line.title ?? '',
      condition: line.condition ?? null,
      outcome: decided?.outcome ?? (mayOpen ? 'WAITING' : 'NOT_REACHED'),
      note: null,
      task_id: decided?.task?.id ?? null,
      task_number: decided?.task?.number ?? null,
      task_state: decided?.task?.state ?? null,
      at: decided?.at ?? null,
    });
  });
  const { id, rule, event_code, source_ref, created_at } = run;
  return { id, rule, event_code, source_ref, outcome: 'MATCHED', mismatch: null, steps, created_at };
}

export function createTaskRunsHandlers(db: TaskRulesDb): RequestHandler[] {
  return [
    http.get('*/v1/task-rule-runs', ({ request }) => {
      const q = new URL(request.url).searchParams;
      const [rule, source] = [q.get('rule_id'), q.get('source_ref')];
      const items = db.runs.filter((run) => (!rule || run.rule.id === rule) && (!source || run.source_ref === source)).map(shown);
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } } satisfies Schemas['TaskRuleRunPage']);
    }),
    http.get('*/v1/task-progress', ({ request }) => {
      const source = new URL(request.url).searchParams.get('request_id');
      const opened = db.runs.filter((run) => run.source_ref === source).flatMap((run) => [...run.decided.values()].flatMap((step) => step.task ?? []));
      return HttpResponse.json({ done: opened.filter((task) => task.state === 'DONE').length, total: opened.length } satisfies Schemas['TaskProgress']);
    }),
  ];
}
