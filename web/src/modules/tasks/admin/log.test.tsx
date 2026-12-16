import type { Schemas } from '@datropix/api-client';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTaskRulesDb, createTaskRulesHandlers, mockRule } from '@/mocks/taskRulesMock';
import { linkTaskRules } from '@/mocks/taskRunsMock';
import { createTasksDb, createTasksHandlers, seedAnswerTasks } from '@/mocks/tasksHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { renderScreen } from '@/test/fakeApi';
import { TasksPage } from '../TasksPage';
import { RulesPage } from './RulesPage';
import type { TaskRuleLine } from './ruleModel';

vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 8_000 });

const ADMIN = grantedPermissions(['tasks.rule.manage', 'tasks.task.read', 'approvals.type.manage']);
const line = (patch: Partial<TaskRuleLine>): TaskRuleLine => ({ ...mockRule(1).lines[0]!, ...patch });
const rule = mockRule(1, {
  lines: [
    line({ title: 'Name the cover person' }),
    line({ title: 'Prepare the handover', after: { line: 0 } }),
    line({ title: 'Book a flight', condition: { all: [{ field: 'request.days', op: 'gte', value: 99 }] } as never }),
  ],
});

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const tasks = createTasksDb({ people });
  seedAnswerTasks(tasks);
  const approvals = createApprovalsDb();
  const rules = createTaskRulesDb([structuredClone(rule)]);
  linkTaskRules(rules, tasks, approvals);
  const asked: URL[] = [];
  const client = createMockApiClient([
    http.get('*', ({ request }) => {
      asked.push(new URL(request.url));
      return undefined;
    }),
    ...extra,
    ...createTaskRulesHandlers(rules),
    ...createTasksHandlers(tasks),
    ...createApprovalsHandlers(approvals),
    ...createPeopleHandlers(people),
  ]);
  const request = approvals.requests[0]!;
  Object.assign(request, { status: 'APPROVED', current_step: null, decided_at: '2026-12-12T08:00:00Z' });
  approvals.onClosed!(request);
  return { client, tasks, request, asked };
}
const runsAsked = (asked: URL[]) => asked.filter((url) => url.pathname.endsWith('/v1/task-rule-runs'));

beforeEach(() => {
  window.localStorage.clear();
  window.history.replaceState(null, '', '/tasks');
});

describe('What the rules did with a request (T-0199)', () => {
  it('says how many tasks are done, what waits for what, and why a step did not open', async () => {
    const { client, tasks, request } = setup();
    const { user } = renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en', permissions: ADMIN });
    const log = await screen.findByRole('region', { name: 'What the rules did with this request' });
    expect(await within(log).findByText('Tasks done: 0 of 1')).toBeInTheDocument();
    const steps = within(within(log).getByText('Rule 1').closest('li')!).getAllByRole('listitem');
    expect(steps[0]).toHaveTextContent(/TSK-.*New/);
    expect(steps[1]).toHaveTextContent('Waiting for task 1 to be done.');
    expect(steps[2]).toHaveTextContent('Not opened: its condition was not true.');

    const first = tasks.tasks.find((task) => task.title === 'Name the cover person')!;
    first.state = 'DONE';
    tasks.onDone!(first);
    await user.click(screen.getByRole('button', { name: /Refresh/ }));
    expect(await within(log).findByText('Tasks done: 1 of 2')).toBeInTheDocument();
    expect(within(log).queryByText(/Waiting for/)).toBeNull();
  });

  it('is neither asked for nor shown without the right to manage rules', async () => {
    const { client, request, asked } = setup();
    renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en', permissions: grantedPermissions(['tasks.task.read']) });
    expect(await screen.findByRole('link', { name: 'Name the cover person' })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'What the rules did with this request' })).toBeNull();
    expect(runsAsked(asked)).toHaveLength(0);
  });
});

describe('The log of a rule', () => {
  it('gives the reason of each outcome in words, and the way to the request', async () => {
    const step = (n: number, patch: Partial<Schemas['TaskRuleStep']>): Schemas['TaskRuleStep'] => ({
      line: n,
      after_line: null,
      title: `Step ${n + 1}`,
      condition: null,
      outcome: 'OPENED',
      note: null,
      task_id: null,
      task_number: null,
      task_state: null,
      at: null,
      ...patch,
    });
    const run = { id: 'a', rule: { id: rule.id, name_ar: 'ق', name_en: 'Rule 1' }, event_code: 'REQUEST_APPROVED', source_ref: 'r-1', created_at: '2026-12-12T08:00:00Z' };
    const { client, asked } = setup([
      http.get('*/v1/task-rule-runs', () =>
        HttpResponse.json({
          items: [
            {
              ...run,
              outcome: 'MATCHED',
              mismatch: null,
              steps: [
                step(0, { task_id: 't-1', task_number: 'TSK-2026-000077', task_state: 'CANCELLED', note: 'ASSIGNEE_FALLBACK' }),
                step(1, { after_line: 0, outcome: 'NOT_REACHED' }),
                step(2, { outcome: 'NO_ASSIGNEE' }),
              ],
            },
            { ...run, id: 'b', outcome: 'NOT_MATCHED', mismatch: 'AMOUNT', steps: [] },
          ],
          page: { has_more: false, next_cursor: null },
        } satisfies Schemas['TaskRuleRunPage']),
      ),
    ]);
    const { user } = renderScreen(<RulesPage />, { client, locale: 'en', permissions: ADMIN });
    await user.click(await screen.findByRole('button', { name: 'Log of "Rule 1"' }));
    const log = await screen.findByRole('dialog', { name: 'Log of "Rule 1"' });
    expect(await within(log).findByText('Tasks done: 0 of 1')).toBeInTheDocument();
    expect(within(log).getByRole('link', { name: 'TSK-2026-000077' })).toHaveAttribute('href', '/tasks/t-1');
    expect(within(log).getByText(/went to the HR administrator role/)).toBeInTheDocument();
    expect(within(log).getByText(/task 1 before it never opened or was cancelled/)).toBeInTheDocument();
    expect(within(log).getByText(/there is nobody to give it to/)).toBeInTheDocument();
    expect(within(log).getByText(/the amount is not greater/)).toBeInTheDocument();
    expect(within(log).getAllByRole('link', { name: 'Open the request' })[0]).toHaveAttribute('href', '/requests/r-1');
    expect(log.textContent).not.toMatch(/NOT_|NO_|OPENED|_FALLBACK/);
    expect(runsAsked(asked)[0]!.searchParams.get('rule_id')).toBe(rule.id);
  });
});

describe('Results sent to me', () => {
  it('lists done tasks to read only: no board, no filters, no bulk actions', async () => {
    const { client, asked } = setup();
    window.localStorage.setItem('datropix.tasks.layout', 'board');
    const { user } = renderScreen(<TasksPage />, { client, locale: 'en', permissions: ADMIN });
    await user.click(await screen.findByRole('button', { name: 'Results sent to me' }));
    expect(await screen.findByRole('link', { name: 'تحديد من يغطي العمل' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'تسليم الأجهزة والصلاحيات' })).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Board' })).toBeNull();
    expect(screen.queryByLabelText('State')).toBeNull();
    const query = asked.filter((url) => url.pathname.endsWith('/v1/tasks')).at(-1)!.searchParams;
    expect([query.get('view'), query.get('include_closed'), query.get('state')]).toEqual(['RECEIVED', 'true', null]);
    await waitFor(() => expect(window.location.search).toContain('tab=told'));
  });
});
