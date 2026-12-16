import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { MOCK_HR, type MockRequest, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { DESK_TEMPLATE_ID, type TaskRulesDb, createTaskRulesDb, createTaskRulesHandlers, mockRule } from '@/mocks/taskRulesMock';
import { FINANCE_ROLE_ID, addOpenedTask, createTasksDb, createTasksHandlers } from '@/mocks/tasksHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { RequestTypeDesigner } from '@/modules/approvals/designer/RequestTypeDesigner';
import { renderScreen } from '@/test/fakeApi';
import { RulesPage } from './RulesPage';

vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 8_000 });

const ADMIN = grantedPermissions(['tasks.rule.manage', 'tasks.task.read', 'approvals.type.manage']);

function setup(rules: TaskRulesDb = createTaskRulesDb(), extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const tasks = createTasksDb({ people });
  const approvals = createApprovalsDb();
  const sent: Array<{ method: string; path: string; body: unknown }> = [];
  const asked: URL[] = [];
  const spy = http.all('*', async ({ request }) => {
    const url = new URL(request.url);
    if (request.method === 'GET') asked.push(url);
    else sent.push({ method: request.method, path: url.pathname, body: await request.clone().json() });
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...extra,
    ...createTaskRulesHandlers(rules),
    ...createTasksHandlers(tasks),
    ...createApprovalsHandlers(approvals),
    ...createPeopleHandlers(people),
  ]);
  return { client, rules, tasks, approvals, sent, asked };
}

beforeEach(() => window.history.replaceState(null, '', '/tasks/rules'));

describe('Automatic tasks page (spec 11 §7)', () => {
  it('reads a rule as when / if / then, and never offers to turn on one whose event the server does not raise', async () => {
    const { client } = setup(
      createTaskRulesDb([
        mockRule(1, { condition: { request_type_codes: ['leave.annual'], min_amount: 500_000 } }),
        ...createTaskRulesDb().rules.slice(1),
      ]),
    );
    renderScreen(<RulesPage />, { client, locale: 'en', permissions: ADMIN });
    const on = await screen.findByRole('article', { name: 'Rule 1' });
    expect(within(on).getByText('On')).toBeInTheDocument();
    expect(within(on).getByText('A request is finally approved')).toBeInTheDocument();
    expect(await within(on).findByText('Request type: Annual leave request')).toBeInTheDocument();
    expect(within(on).getByText(/Amount greater than 5,000/)).toBeInTheDocument();
    expect(within(on).getByText("For: The employee's direct manager")).toBeInTheDocument();
    expect(within(on).getByText('Due in 3 days')).toBeInTheDocument();

    const loan = screen.getByRole('article', { name: 'Disburse approved loans' });
    expect(within(loan).getByText('Not available yet')).toBeInTheDocument();
    expect(loan).toHaveTextContent(/For: .*Finance officer/);
    expect(within(loan).queryByRole('button', { name: /Turn on/ })).toBeNull();
    const later = screen.getByRole('region', { name: 'Events that are not available yet' });
    expect(within(later).getByText('A new employee is hired')).toBeInTheDocument();
  });

  it('turns a rule on with its whole body and version; a stale one offers to load it again', async () => {
    const { client, sent, rules } = setup();
    const { user } = renderScreen(<RulesPage />, { client, locale: 'en', permissions: ADMIN });
    await user.click(await screen.findByRole('button', { name: 'Turn on "Follow up every approved request"' }));
    expect(await screen.findByText('The rule "Follow up every approved request" is on now.')).toBeInTheDocument();
    expect(sent[0]?.body).toMatchObject({ enabled: true, version: 1, event_code: 'REQUEST_APPROVED', lines: [{ title: 'متابعة تنفيذ طلب {employee}' }] });

    rules.rules[0]!.version = 9;
    // The list still holds version 2.
    rules.rules[0] = { ...rules.rules[0]! };
    await user.click(screen.getByRole('button', { name: 'Turn off "Follow up every approved request"' }));
    expect(await screen.findByText(/Someone else just changed this rule/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Turn off "Follow up every approved request"' })).toBeInTheDocument());
  });

  it('adds a rule: only raised events, required fields, a template fills whom and when', async () => {
    const { client, sent } = setup();
    const { user } = renderScreen(<RulesPage />, { client, locale: 'en', permissions: ADMIN });
    await user.click(await screen.findByRole('button', { name: 'New rule' }));
    const dialog = await screen.findByRole('dialog', { name: 'New task rule' });
    const events = within(dialog).getByLabelText(/^Event/);
    expect(within(events).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'A request is finally approved',
      'A leave is finally approved',
    ]);
    expect(within(dialog).getByLabelText(/^Due in/)).toHaveValue('3');

    await user.click(within(dialog).getByRole('button', { name: 'Save rule' }));
    expect(within(dialog).getByLabelText(/^Task title/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByLabelText(/^Role/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByLabelText(/^Name in English/)).toHaveAttribute('aria-invalid', 'true');
    expect(sent).toHaveLength(0);

    await user.click(await within(dialog).findByRole('checkbox', { name: 'Annual leave request' }));
    await user.type(within(dialog).getByLabelText(/^Amount greater than/), '1,000');
    await user.selectOptions(await within(dialog).findByLabelText(/^From a template/), 'Prepare a desk');
    expect(within(dialog).getByLabelText(/^Due in/)).toHaveValue('5');
    expect(within(dialog).getByLabelText(/^Role/)).toHaveValue(FINANCE_ROLE_ID);
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'تجهيز');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Desk');
    await user.click(within(dialog).getByRole('button', { name: 'Save rule' }));
    expect(await screen.findByText('Rule saved.')).toBeInTheDocument();
    expect(sent[0]).toMatchObject({
      method: 'POST',
      path: '/v1/task-rules',
      body: {
        event_code: 'REQUEST_APPROVED',
        condition: { request_type_codes: ['leave.annual'], min_amount: 100_000 },
        lines: [{ template_id: DESK_TEMPLATE_ID, title: null, assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID }, due: { kind: 'AFTER_EVENT', days: 5 } }],
        enabled: true,
        version: null,
      },
    });
    expect(screen.getByRole('article', { name: 'Desk' })).toBeInTheDocument();
  });

  it('puts a field the server refuses under that field, and keeps what it does not show', async () => {
    const refuse = http.put('*/v1/task-rules/:id', () =>
      HttpResponse.json(
        { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'lines[0].title', code: 'UNKNOWN_PLACEHOLDER' }] } },
        { status: 422 },
      ),
    );
    const base = mockRule(1);
    const rule = mockRule(1, { lines: [{ ...base.lines[0]!, blocks_settlement: true, due: { kind: 'EVENT_DATE', days: -2 }, contract_types: ['FIXED'] }] });
    const { client, sent } = setup(createTaskRulesDb([rule]), [refuse]);
    const { user } = renderScreen(<RulesPage />, { client, locale: 'en', permissions: ADMIN });
    expect(await screen.findByText(/This task does not open now/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Edit "Rule 1"' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit task rule' });
    await user.click(within(dialog).getByRole('button', { name: 'Save rule' }));
    const title = within(dialog).getByLabelText(/^Task title/);
    await waitFor(() => expect(title).toHaveAttribute('aria-invalid', 'true'));
    expect(title).toHaveAccessibleDescription(/use {employee}/);
    expect(sent[0]?.body).toMatchObject({
      lines: [{ blocks_settlement: true, contract_types: ['FIXED'], due: { kind: 'EVENT_DATE', days: -2 } }],
    });
  });

  it('without the permission: the denied state, and nothing is asked', async () => {
    const { client, asked } = setup();
    renderScreen(<RulesPage />, { client, permissions: grantedPermissions([]) });
    expect(await screen.findByText('لا تملك صلاحية إدارة المهام التلقائية.')).toBeInTheDocument();
    expect(asked).toHaveLength(0);
  });
});

describe('Tasks after the approval, in the request type', () => {
  it('lists the rules that cover the type and adds one bound to it', async () => {
    const { client, approvals, sent, asked } = setup(
      createTaskRulesDb([
        mockRule(1),
        mockRule(2, { condition: { request_type_codes: ['leave.annual', 'other'] } }),
        mockRule(3, { condition: { request_type_codes: ['other'] } }),
        mockRule(4, { event_code: 'LOAN_APPROVED' }),
        mockRule(5, { event_code: 'LEAVE_APPROVED' }),
      ]),
    );
    const type = approvals.types.find((item) => item.code === 'leave.annual')!;
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=after`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en', permissions: ADMIN });
    const section = await screen.findByRole('region', { name: 'Tasks that open after the approval' });
    expect(await within(section).findByRole('article', { name: 'Rule 1' })).toHaveTextContent('For all request types');
    expect(within(section).getByRole('article', { name: 'Rule 2' })).toHaveTextContent('Shared with other types');
    expect(within(section).queryByRole('article', { name: 'Rule 3' })).toBeNull();
    expect(within(section).queryByRole('article', { name: 'Rule 4' })).toBeNull();
    expect(within(section).getByRole('article', { name: 'Rule 5' })).toBeInTheDocument();
    expect(asked.find((url) => url.pathname.endsWith('/v1/task-rules'))!.searchParams.get('request_type_code')).toBe('leave.annual');

    await user.click(within(section).getByRole('button', { name: 'Edit "Rule 1"' }));
    expect(await screen.findByText(/also covers other request types/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Cancel' }));

    await user.click(within(section).getByRole('button', { name: 'Add tasks after the approval' }));
    const dialog = await screen.findByRole('dialog', { name: 'New task rule' });
    expect(within(dialog).queryByLabelText(/^Event/)).toBeNull();
    expect(within(dialog).getByLabelText(/^Name in English/)).toHaveValue('Tasks after approval: Annual leave request');
    expect((within(dialog).getByLabelText(/^Name in Arabic/) as HTMLInputElement).value).toMatch(/^مهام بعد اعتماد: /);
    await user.type(within(dialog).getByLabelText(/^Task title/), 'Arrange cover');
    await user.selectOptions(within(dialog).getByLabelText(/^For whom/), 'SUBJECT_MANAGER');
    await user.click(within(dialog).getByRole('button', { name: 'Save rule' }));
    expect(await within(section).findByRole('article', { name: 'Tasks after approval: Annual leave request' })).toBeInTheDocument();
    expect(sent[0]?.body).toMatchObject({ event_code: 'REQUEST_APPROVED', condition: { request_type_codes: ['leave.annual'] } });
  });

  it('takes a rule off the list when an edit leaves this type out of it', async () => {
    const { client, approvals } = setup(createTaskRulesDb([mockRule(2, { condition: { request_type_codes: ['leave.annual', 'other'] } })]));
    const type = approvals.types.find((item) => item.code === 'leave.annual')!;
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=after`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en', permissions: ADMIN });
    const section = await screen.findByRole('region', { name: 'Tasks that open after the approval' });
    await user.click(await within(section).findByRole('button', { name: 'Edit "Rule 2"' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(await within(dialog).findByRole('checkbox', { name: 'Annual leave request' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save rule' }));
    expect(await screen.findByText('Rule saved.')).toBeInTheDocument();
    await waitFor(() => expect(within(section).queryByRole('article', { name: 'Rule 2' })).toBeNull());
  });
});

describe('Tasks an approved request opened', () => {
  function approved(api: ReturnType<typeof setup>): MockRequest {
    const request = api.approvals.requests[0]!;
    request.status = 'APPROVED';
    request.current_step = null;
    request.decided_at = '2026-12-12T08:00:00Z';
    addOpenedTask(api.tasks, {
      title: 'صرف العهدة',
      requestId: request.id,
      subject: null,
      byRole: true,
      dueDays: 3,
      rule: { id: 'r', name_ar: 'ق', name_en: 'R' },
    });
    return request;
  }

  it('shows each task, for whom, its state and due date, with a way to the settings', async () => {
    const api = setup();
    const request = approved(api);
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, locale: 'en', permissions: ADMIN });
    const section = await screen.findByRole('region', { name: 'Tasks this request opened' });
    const link = await within(section).findByRole('link', { name: 'صرف العهدة' });
    expect(link.getAttribute('href')).toMatch(/^\/tasks\//);
    const row = link.closest('li')!;
    expect(row).toHaveTextContent('New');
    expect(row).toHaveTextContent('Finance officer');
    expect(row).toHaveTextContent('Due on');
    expect(within(section).getByRole('link', { name: 'What opens after this type is approved?' })).toHaveAttribute(
      'href',
      `/admin/request-types/${request.request_type_id}?tab=after`,
    );
    const asked = api.asked.find((url) => url.searchParams.get('record_id') === request.id)!;
    expect(asked.searchParams.get('view')).toBe('ALL');
    expect(asked.searchParams.get('include_closed')).toBe('true');
  });

  it('without the right to read others\' tasks: asks for his own and says so; nothing before the approval', async () => {
    const api = setup();
    const request = approved(api);
    api.tasks.tasks = [];
    const view = renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, locale: 'en', permissions: grantedPermissions([]) });
    expect(await screen.findByText(/No task from this request is assigned to you/)).toBeInTheDocument();
    expect(api.asked.filter((url) => url.pathname.endsWith('/v1/tasks')).every((url) => url.searchParams.get('view') === 'MINE')).toBe(true);
    expect(screen.queryByRole('link', { name: 'What opens after this type is approved?' })).toBeNull();
    view.unmount();

    request.status = 'IN_APPROVAL';
    request.current_step = 1;
    request.assignee_membership_id = MOCK_HR;
    renderScreen(<RequestDetailPage id={request.id} />, { client: api.client, locale: 'en', permissions: ADMIN });
    await screen.findByRole('heading', { level: 1 });
    expect(screen.queryByRole('region', { name: 'Tasks this request opened' })).toBeNull();
  });
});
