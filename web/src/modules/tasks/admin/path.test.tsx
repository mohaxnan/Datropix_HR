import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTaskRulesDb, createTaskRulesHandlers, mockRule } from '@/mocks/taskRulesMock';
import { FINANCE_ROLE_ID, createTasksDb, createTasksHandlers } from '@/mocks/tasksHandlers';
import type { ConditionModel } from '@/modules/approvals/approvalsForms';
import { RequestTypeDesigner } from '@/modules/approvals/designer/RequestTypeDesigner';
import { renderScreen } from '@/test/fakeApi';
import { ConditionFields } from './ConditionFields';
import type { Source } from './conditionSources';
import { newRule, type TaskRule, type TaskRuleLine, validateRule } from './ruleModel';

vi.setConfig({ testTimeout: 90_000 });
configure({ asyncUtilTimeout: 8_000 });

type User = ReturnType<typeof userEvent.setup>;
const ADMIN = grantedPermissions(['tasks.rule.manage', 'tasks.task.read', 'approvals.type.manage']);

/** The request type "Annual leave request", open on its tab "After approval". */
async function openType(rules: TaskRule[], extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb();
  const sent: Array<{ lines: TaskRuleLine[] }> = [];
  const client = createMockApiClient([
    http.all('*/v1/task-rules*', async ({ request }) => {
      if (request.method !== 'GET') sent.push((await request.clone().json()) as { lines: TaskRuleLine[] });
      return undefined;
    }),
    ...extra,
    ...createTaskRulesHandlers(createTaskRulesDb(rules)),
    ...createTasksHandlers(createTasksDb({ people })),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees })),
    ...createPeopleHandlers(people),
  ]);
  const type = approvals.types.find((item) => item.code === 'leave.annual')!;
  window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=after`);
  const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en', permissions: ADMIN });
  const section = await screen.findByRole('region', { name: 'Tasks that open after the approval' });
  return { user, section, sent };
}

const step = (n: number) => screen.getByRole('group', { name: `Task ${n}` });

async function addQuestion(user: User, at: HTMLElement, type: string, name: string) {
  await user.click(within(at).getByRole('button', { name: 'Add a question' }));
  await user.click(await screen.findByRole('menuitem', { name: type }));
  const editor = await screen.findByRole('dialog', { name: 'New field' });
  await user.type(within(editor).getByLabelText(/^Label in Arabic/), 'سؤال');
  await user.type(within(editor).getByLabelText(/^Label in English/), name);
  await user.click(within(editor).getByRole('button', { name: 'Add field' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'New field' })).toBeNull());
}

const line = (patch: Partial<TaskRuleLine>): TaskRuleLine => ({ ...mockRule(1).lines[0]!, ...patch });
const YES_NO = { key: 'f1', field_type: 'YES_NO' as const, label_ar: 'هل يلزم بديل؟', label_en: 'Is cover needed', required: true };
const forLeave = { condition: { request_type_codes: ['leave.annual'] } };
/** Task 1 asks a yes/no question; task 2 opens after it when the answer is yes. */
const branching = () =>
  mockRule(1, {
    ...forLeave,
    lines: [
      line({ title: 'Decide on cover', result_fields: [YES_NO] }),
      line({ title: 'Hand over the work', after: { line: 0 }, condition: { all: [{ field: 'result.f1', op: 'eq', value: true }] } as never }),
    ],
  });

describe('Steps after the approval (T-0199)', () => {
  it('builds: leave of 10 days or more, the manager names the cover person, then a role gets the handover', async () => {
    const { user, section, sent } = await openType([]);
    await user.click(await within(section).findByRole('button', { name: 'Add tasks after the approval' }));
    await screen.findByRole('dialog', { name: 'New task rule' });

    const first = step(1);
    await user.type(within(first).getByLabelText(/^Task title/), 'Name the cover person');
    await user.selectOptions(within(first).getByLabelText(/^For whom/), 'SUBJECT_MANAGER');
    const add = within(first).getByRole('button', { name: 'Add a condition' });
    await waitFor(() => expect(add).toBeEnabled());
    await user.click(add);
    const condition = within(first).getByRole('group', { name: 'Condition 1' });
    await user.selectOptions(within(condition).getByLabelText('Ask about'), 'request.days');
    expect(within(condition).getByLabelText('Comparison')).toHaveValue('gte');
    await user.type(within(condition).getByRole('textbox'), '10');
    await addQuestion(user, first, 'Short text', 'Cover person');
    expect(sent).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'Add a task that opens after task 1' }));
    // The first step is now read as a sentence, without a key or a code.
    expect(step(1)).toHaveTextContent(/Only if: ".*days.*" is 10 or more/i);
    expect(step(1)).toHaveTextContent('Writes when closing: Cover person');
    const second = step(2);
    expect(within(second).getByLabelText('Opens')).toHaveDisplayValue('When task 1 is done: Name the cover person');
    await waitFor(() => expect(within(second).getByLabelText(/^Task title/)).toHaveFocus());
    await user.type(within(second).getByLabelText(/^Task title/), 'Prepare the handover');
    await user.selectOptions(await within(second).findByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.click(within(second).getByRole('checkbox', { name: 'Whoever sent the request' }));

    await user.click(screen.getByRole('button', { name: 'Save rule' }));
    const card = await within(section).findByRole('article');
    expect(sent).toHaveLength(1);
    expect(sent[0]!.lines).toMatchObject([
      {
        after: null,
        assignee: { kind: 'SUBJECT_MANAGER' },
        condition: { all: [{ field: 'request.days', op: 'gte', value: 10 }] },
        result_fields: [{ key: 'f1', field_type: 'SHORT_TEXT', label_en: 'Cover person' }],
      },
      { after: { line: 0 }, assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID }, condition: null, result_to: [{ kind: 'REQUESTER' }] },
    ]);
    expect(card).toHaveTextContent('When task 1 is done');
    expect(card).toHaveTextContent('Told the result: Whoever sent the request');
    expect(card.textContent).not.toMatch(/request\.|result\.|SUBJECT_MANAGER|\bf1\b/);
  });

  it('opens the next step by the answer of the one before, and reads so', async () => {
    const { user, section, sent } = await openType([branching()]);
    const card = await within(section).findByRole('article', { name: 'Rule 1' });
    expect(card).toHaveTextContent('Only if: "Is cover needed" is Yes');
    await user.click(within(card).getByRole('button', { name: 'Edit "Rule 1"' }));
    await user.click(await screen.findByRole('button', { name: 'Edit task 2' }));
    const condition = within(step(2)).getByRole('group', { name: 'Condition 1' });
    expect(within(condition).getByLabelText('Ask about')).toHaveDisplayValue('Is cover needed');
    await user.click(screen.getByRole('button', { name: 'Save rule' }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.lines[1]).toMatchObject({ after: { line: 0 }, condition: { all: [{ field: 'result.f1', op: 'eq', value: true }] } });
  });

  it('when the question a condition uses is removed, the save asks for the condition again', async () => {
    const { user, section, sent } = await openType([branching()]);
    await user.click(await within(section).findByRole('button', { name: 'Edit "Rule 1"' }));
    await user.click(await screen.findByRole('button', { name: 'Edit task 1' }));
    await user.click(within(step(1)).getByRole('button', { name: 'Remove "Is cover needed"' }));
    expect(step(2)).toHaveTextContent('a condition that is not complete yet');
    await user.click(screen.getByRole('button', { name: 'Save rule' }));
    // The step with the problem opens by itself.
    expect(await within(step(2)).findByLabelText('Ask about')).toHaveAttribute('aria-invalid', 'true');
    expect(sent).toHaveLength(0);
    await user.click(within(step(2)).getByRole('button', { name: 'Remove condition 1' }));
    await user.click(screen.getByRole('button', { name: 'Save rule' }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.lines).toMatchObject([{ result_fields: [] }, { after: { line: 0 }, condition: null }]);
  });

  it('a step cannot move above the one it waits for; removing that one leaves it with the event', async () => {
    const { user, section, sent } = await openType([
      mockRule(1, { ...forLeave, lines: [line({ title: 'First task' }), line({ title: 'Second task', after: { line: 0 } }), line({ title: 'Third task' })] }),
    ]);
    await user.click(await within(section).findByRole('button', { name: 'Edit "Rule 1"' }));
    expect(await screen.findByRole('button', { name: 'Move task 2 up' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Move task 3 up' }));
    expect(step(2)).toHaveTextContent('Third task');
    expect(step(3)).toHaveTextContent('Opens when task 1 is done');
    await user.click(screen.getByRole('button', { name: 'Remove task 1' }));
    expect(step(2)).toHaveTextContent('Opens at once');
    await user.click(screen.getByRole('button', { name: 'Save rule' }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.lines).toMatchObject([
      { title: 'Third task', after: null },
      { title: 'Second task', after: null },
    ]);
  });

  it('puts what the server refuses in a closed step under its field', async () => {
    const refuse = http.put('*/v1/task-rules/:id', () =>
      HttpResponse.json(
        { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'lines[1].condition.all[0].value', code: 'INVALID_VALUE' }] } },
        { status: 422 },
      ),
    );
    const { user, section } = await openType([branching()], [refuse]);
    await user.click(await within(section).findByRole('button', { name: 'Edit "Rule 1"' }));
    await user.click(await screen.findByRole('button', { name: 'Save rule' }));
    const condition = await within(step(2)).findByRole('group', { name: 'Condition 1' });
    await waitFor(() => expect(condition.querySelector('[aria-invalid="true"]')).not.toBeNull());
  });
});

const PRINCIPAL: Source = { path: 'request.principal', field: { key: 'principal', field_type: 'AMOUNT', label_ar: 'المبلغ', label_en: 'Amount', required: false } };

function TwoAmounts() {
  const [model, setModel] = useState<ConditionModel>({
    kind: 'simple',
    join: 'all',
    rows: [
      { field: 'request.principal', op: 'gte', value: '100000' },
      { field: 'request.principal', op: 'lt', value: '500000' },
    ],
  });
  return <ConditionFields model={model} sources={[PRINCIPAL]} loading={false} id={1} error={() => undefined} onChange={setModel} />;
}

describe('Condition rows', () => {
  it('after a removal the remaining row shows its own amount', async () => {
    const { user } = renderScreen(<TwoAmounts />, { client: createMockApiClient([]), locale: 'en', permissions: ADMIN });
    const before = (await screen.findAllByRole('textbox')).map((input) => (input as HTMLInputElement).value);
    expect(before[0]).not.toBe(before[1]);
    await user.click(screen.getByRole('button', { name: 'Remove condition 1' }));
    expect(screen.getAllByRole('textbox').map((input) => (input as HTMLInputElement).value)).toEqual([before[1]]);
  });
});

describe('What the server would accept silently', () => {
  const draft = () => {
    const rule = newRule('REQUEST_APPROVED', 3, { nameAr: 'قاعدة', nameEn: 'Rule', typeCodes: ['loan'] });
    rule.lines[0] = {
      ...rule.lines[0]!,
      title: 'Follow up',
      kind: 'SUBJECT',
      condition: { kind: 'simple', join: 'all', rows: [{ field: 'request.days', op: 'gte', value: '10' }] },
    };
    return rule;
  };

  it('refuses a condition on what the chosen requests do not carry, unless it could not be read', () => {
    expect(validateRule(draft(), null, { request: new Map([['request.principal', 'AMOUNT']]) }).errors).toEqual({ 'lines[0].condition.all[0].field': 'NOT_IN_REQUEST' });
    expect(validateRule(draft(), null, { request: null }).errors).toEqual({});
  });

  it('asks for a whole number where the request carries one, and for none with "is filled in"', () => {
    const request = new Map([['request.days', 'NUMBER' as const]]);
    const rule = draft();
    rule.lines[0]!.condition = { kind: 'simple', join: 'all', rows: [{ field: 'request.days', op: 'gte', value: 'ten' }] };
    expect(validateRule(rule, null, { request }).errors).toEqual({ 'lines[0].condition.all[0].value': 'NOT_A_NUMBER' });
    rule.lines[0]!.condition = { kind: 'simple', join: 'all', rows: [{ field: 'request.days', op: 'is_set', value: '' }] };
    expect(validateRule(rule, null, { request }).errors).toEqual({});
  });
});
