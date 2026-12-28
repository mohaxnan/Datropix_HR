import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type MockRun, createTaskRunsHandlers } from './taskRunsMock';
import { FINANCE_ROLE_ID } from './tasksHandlers';

type TaskRule = Schemas['TaskRule'];
type TaskRuleInput = Schemas['TaskRuleInput'];
type TaskEventDef = Schemas['TaskEventDef'];
type TaskTemplate = Schemas['TaskTemplate'];

export interface TaskRulesDb {
  rules: TaskRule[];
  templates: TaskTemplate[];
  /** Newest first. */
  runs: MockRun[];
}

export const DESK_TEMPLATE_ID = '7e000000-0000-4000-8000-000000000001';

const event = (code: string, source: Schemas['TaskSource'], days: number, available = false): TaskEventDef => ({
  code,
  source,
  record_type: null,
  proof_mode: 'SELF',
  proof_state: null,
  default_due_days: days,
  available,
  title_key: 'tasks.auto.request_follow_up',
});

/** The catalogue as the server gives it today: only two events are raised. */
export const MOCK_EVENTS: TaskEventDef[] = [
  event('REQUEST_APPROVED', 'REQUEST', 3, true),
  event('LEAVE_APPROVED', 'LEAVE', 1, true),
  event('LOAN_APPROVED', 'LOAN', 3),
  event('LETTER_APPROVED', 'LETTER', 2),
  event('EMPLOYEE_HIRED', 'ONBOARDING', 3),
  // Listed as the server lists it; never offered to the rules: the exit plans own it (T-0258).
  event('EOS_CASE_OPENED', 'OFFBOARDING', 3),
];

const ruleId = (n: number) => `7c100000-0000-4000-8000-${String(n).padStart(12, '0')}`;

export function mockRule(n: number, patch: Partial<TaskRule> = {}): TaskRule {
  return {
    id: ruleId(n),
    event_code: 'REQUEST_APPROVED',
    name_ar: `قاعدة ${n}`,
    name_en: `Rule ${n}`,
    condition: null,
    lines: [
      {
        template_id: null,
        title: 'متابعة تنفيذ طلب {employee}',
        details: null,
        checklist: [],
        priority: null,
        assignee: { kind: 'SUBJECT_MANAGER', membership_id: null, role_id: null },
        due: { kind: 'AFTER_EVENT', days: 3 },
        blocks_settlement: false,
        termination_reasons: [],
        contract_types: [],
      },
    ],
    proof_mode: 'SELF',
    proof_state: null,
    escalation_role_id: null,
    escalation_days: null,
    reassign_allowed: true,
    enabled: true,
    seeded: false,
    updated_at: '2026-12-10T08:00:00Z',
    version: 1,
    ...patch,
  };
}

/** One working rule, the server's seeded loan rule (off: its event is not raised yet) and one template. */
export function createTaskRulesDb(rules?: TaskRule[]): TaskRulesDb {
  return {
    rules: rules ?? [
      mockRule(1, { name_ar: 'متابعة كل طلب معتمد', name_en: 'Follow up every approved request', enabled: false }),
      mockRule(2, {
        event_code: 'LOAN_APPROVED',
        name_ar: 'صرف السلف المعتمدة',
        name_en: 'Disburse approved loans',
        lines: [{ title: 'صرف سلفة {employee}', assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID }, due: { kind: 'AFTER_EVENT', days: 3 } }],
        enabled: false,
        seeded: true,
      }),
    ],
    runs: [],
    templates: [
      {
        id: DESK_TEMPLATE_ID,
        name_ar: 'تجهيز مكتب',
        name_en: 'Prepare a desk',
        title_pattern: 'تجهيز مكتب {employee}',
        details: null,
        priority: 'HIGH',
        due_offset_days: 5,
        assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID, membership_id: null },
        checklist: ['تجهيز المكتب', 'تسليم الجهاز'],
        seeded: true,
        archived_at: null,
        used_by_rules: 0,
        used_by_tasks: 0,
        updated_at: '2026-12-01T08:00:00Z',
        version: 1,
      },
    ],
  };
}

/** The server asks the type for its module; here the code of a built-in type says it. */
function actsOn(rule: TaskRule, code: string): boolean {
  const own = ({ leave: 'LEAVE_APPROVED', loan: 'LOAN_APPROVED', letter: 'LETTER_APPROVED' } as Record<string, string>)[code.split('.')[0]!];
  const codes = rule.condition?.request_type_codes ?? [];
  return (rule.event_code === 'REQUEST_APPROVED' || rule.event_code === own) && (codes.length === 0 || codes.includes(code));
}

function stored(input: TaskRuleInput): Partial<TaskRule> {
  return {
    event_code: input.event_code,
    name_ar: input.name_ar,
    name_en: input.name_en,
    condition: input.condition ?? null,
    lines: input.lines,
    escalation_role_id: input.escalation_role_id ?? null,
    escalation_days: input.escalation_days ?? null,
    reassign_allowed: input.reassign_allowed ?? true,
    enabled: input.enabled ?? true,
  };
}

export function createTaskRulesHandlers(db: TaskRulesDb): RequestHandler[] {
  return [
    ...createTaskRunsHandlers(db),
    http.get('*/v1/task-templates', () => HttpResponse.json({ items: db.templates } satisfies Schemas['TaskTemplateList'])),
    http.get('*/v1/task-rules', ({ request }) => {
      const code = new URL(request.url).searchParams.get('request_type_code');
      const items = code ? db.rules.filter((rule) => actsOn(rule, code)) : db.rules;
      return HttpResponse.json({ items, events: MOCK_EVENTS } satisfies Schemas['TaskRuleList']);
    }),
    http.post('*/v1/task-rules', async ({ request }) => {
      const rule = mockRule(100 + db.rules.length, stored((await request.json()) as TaskRuleInput));
      db.rules.push(rule);
      return HttpResponse.json(rule, { status: 201 });
    }),
    http.put('*/v1/task-rules/:id', async ({ params, request }) => {
      const input = (await request.json()) as TaskRuleInput;
      const rule = db.rules.find((item) => item.id === params.id);
      if (!rule) return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'not found', request_id: null, details: [] } }, { status: 404 });
      if (input.version !== rule.version) {
        // As the server: 409 CONFLICT, the field and the code in the details (`tasks::conflict`).
        return HttpResponse.json({ error: { code: 'CONFLICT', message: 'stale', request_id: null, details: [{ field: 'version', code: 'STATE_CHANGED' }] } }, { status: 409 });
      }
      Object.assign(rule, stored(input), { version: rule.version + 1 });
      return HttpResponse.json(rule);
    }),
  ];
}
