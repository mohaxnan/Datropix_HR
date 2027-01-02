import { configure, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { BUILTIN_FACTS, conditionFacts } from '@/mocks/conditionFactsMock';
import { linkGroupsToApprovals } from '@/mocks/groupsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import ar from '../../../../../packages/i18n/locales/ar/approvals.json';
import en from '../../../../../packages/i18n/locales/en/approvals.json';
import { codeNameKey, factKindOf, factNameKey, offeredFacts } from './conditionFacts';
import { RequestTypeDesigner } from './RequestTypeDesigner';

configure({ asyncUtilTimeout: 8_000 });
vi.setConfig({ testTimeout: 30_000 });
beforeEach(() => window.history.replaceState(null, '', '/'));

/** People and approvals joined like the app's; `overtime_request` stands for a built-in type with facts of its own. */
function mockApi(first: Parameters<typeof createMockApiClient>[0] = []) {
  const people = createPeopleDb({ count: 12 });
  const db = createApprovalsDb({ withRequests: false });
  linkGroupsToApprovals(people.groups, db);
  const type = db.types[0]!;
  Object.assign(type, { code: 'overtime_request', module: 'time' });
  const chain = db.chains.find((candidate) => candidate.request_type_id === type.id)!;
  chain.condition = null;
  const client = createMockApiClient([...first, ...createPeopleHandlers(people), ...createApprovalsHandlers(db)]);
  return { people, db, type, chain, client };
}
type Api = ReturnType<typeof mockApi>;

async function openChain({ client, type, chain }: Api) {
  window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=paths`);
  const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
  await user.click(await screen.findByRole('button', { name: `Edit ${chain.name}` }));
  const dialog = within(await screen.findByRole('dialog', { name: `Edit ${chain.name}` }));
  await dialog.findByRole('button', { name: 'Add condition' });
  const save = async () => {
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  };
  return { user, dialog, save };
}

const unit = (api: Api, code: string) => api.people.orgUnits.find((candidate) => candidate.code === code)!;

describe('conditions by name (T-0236 A2, A2b)', () => {
  it('picks a field, an operator and several departments by name, and says it in the list', async () => {
    const api = mockApi();
    const [first, second] = [unit(api, 'U2'), unit(api, 'U4')];
    const { user, dialog, save } = await openChain(api);
    await user.click(dialog.getByRole('button', { name: 'Add condition' }));
    const field = dialog.getByLabelText('Field');
    expect(within(field).getByRole('group', { name: 'Employee' })).toBeInTheDocument();
    // The server takes no unknown name for a built-in type, so none can be typed.
    expect(within(field).queryByRole('option', { name: 'Another field (type its name)' })).not.toBeInTheDocument();
    await user.selectOptions(field, 'Department');
    await user.selectOptions(dialog.getByLabelText('Operator'), 'in');
    await user.selectOptions(await dialog.findByLabelText('Value'), await dialog.findByRole('option', { name: first.name_en }));
    await user.selectOptions(dialog.getByLabelText('Value'), second.name_en);
    await save();
    expect(api.chain.condition).toEqual({ all: [{ field: 'employee.org_unit_id', op: 'in', value: [first.id, second.id] }] });
    expect(await screen.findByText(`Applies when all of: Department ${en.chains.op.in} ${first.name_en} or ${second.name_en}`)).toBeInTheDocument();
  });

  it('picks a group and a manager, and joins the two with "any"', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    const { user, dialog, save } = await openChain(api);
    await user.click(dialog.getByRole('button', { name: 'Add condition' }));
    await user.selectOptions(dialog.getByLabelText('Field'), 'Employee group');
    await user.selectOptions(dialog.getByLabelText('Value'), await dialog.findByRole('option', { name: group.name_en }));
    await user.click(dialog.getByRole('button', { name: 'Close editing of condition 1' }));
    await user.click(dialog.getByRole('button', { name: 'Add condition' }));
    await user.selectOptions(dialog.getByLabelText('Field'), 'Direct manager');
    const manager = api.people.employees[0]!;
    await waitFor(() => expect(dialog.getByLabelText('Value').querySelector(`option[value="${manager.id}"]`)).not.toBeNull());
    await user.selectOptions(dialog.getByLabelText('Value'), manager.id);
    await user.selectOptions(dialog.getByLabelText(en.chains.join), 'any');
    await save();
    expect(api.chain.condition).toEqual({
      any: [
        { field: 'employee.group_ids', op: 'has_any', value: [group.id] },
        { field: 'employee.manager_id', op: 'eq', value: manager.id },
      ],
    });
  });

  it.each([
    ['one leaf with no list around it', { field: 'employee.service_months', op: 'gte', value: 12 }],
    ['a typed name the catalogue does not know', { all: [{ field: 'request.old_fact', op: 'eq', value: '101' }] }],
    ['a nested condition', { any: [{ all: [{ field: 'employee.in_probation', op: 'eq', value: true }, { field: 'request.minutes', op: 'gt', value: 60 }] }, { field: 'request.on_behalf', op: 'eq', value: true }] }],
    ['a number kept in a list', { all: [{ field: 'request.minutes', op: 'in', value: [60, 120] }] }],
  ])('saves %s exactly as it was', async (_, condition) => {
    const api = mockApi();
    api.chain.condition = structuredClone(condition) as never;
    const typeUrl = `/admin/request-types/${api.type.id}?tab=paths`;
    window.history.replaceState(null, '', typeUrl);
    const { user } = renderScreen(<RequestTypeDesigner id={api.type.id} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: `Edit ${api.chain.name}` }));
    const dialog = within(await screen.findByRole('dialog', { name: `Edit ${api.chain.name}` }));
    await dialog.findByRole('button', { name: new RegExp(`${en.chains.addCondition}|${en.chains.clearCondition}`) });
    await user.type(dialog.getByLabelText(/^Path name/), ' 2');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(api.chain.name).toMatch(/ 2$/));
    expect(api.chain.condition).toEqual(condition);
  });

  it('sends a code that looks like a number as text, also in a row that was stored with another one', async () => {
    const api = mockApi();
    Object.assign(api.type, { code: 'discipline_penalty', module: 'discipline' });
    const list = http.get('*/v1/discipline/violation-types', () =>
      HttpResponse.json({ items: [{ id: 'v1', code: 'LATE', name_ar: 'تأخر', name_en: 'Late' }, { id: 'v2', code: '101', name_ar: 'غياب', name_en: 'Absence' }] }),
    );
    const client = createMockApiClient([list, ...createPeopleHandlers(api.people), ...createApprovalsHandlers(api.db)]);
    api.chain.condition = { all: [{ field: 'request.violation_code', op: 'eq', value: 'LATE' }] } as never;
    const { user, dialog, save } = await openChain({ ...api, client });
    await user.click(dialog.getByRole('button', { name: 'Edit condition 1' }));
    await user.selectOptions(dialog.getByLabelText('Value'), await dialog.findByRole('option', { name: 'Absence' }));
    await save();
    expect(api.chain.condition).toEqual({ all: [{ field: 'request.violation_code', op: 'eq', value: '101' }] });
  });

  it('keeps an untouched row as stored when another one is added', async () => {
    const api = mockApi();
    const old = { field: 'request.minutes', op: 'in', value: [60, 120] };
    api.chain.condition = { all: [old] } as never;
    const { user, dialog, save } = await openChain(api);
    await user.click(dialog.getByRole('button', { name: 'Add condition' }));
    await user.selectOptions(dialog.getByLabelText('Field'), 'In probation');
    await user.selectOptions(dialog.getByLabelText('Value'), 'true');
    await save();
    expect(api.chain.condition).toEqual({ all: [old, { field: 'employee.in_probation', op: 'eq', value: true }] });
  });

  it('says a nested condition in words, and an id nobody knows as an item that is gone', async () => {
    const api = mockApi();
    api.chain.condition = {
      any: [
        { all: [{ field: 'employee.in_probation', op: 'eq', value: true }, { field: 'request.minutes', op: 'gt', value: 60 }] },
        { field: 'employee.org_unit_id', op: 'eq', value: '00000000-0000-4000-8000-00000000dead' },
      ],
    } as never;
    renderScreen(<RequestTypeDesigner id={api.type.id} />, { client: api.client, locale: 'en' });
    expect(await screen.findByText(/Applies when: \(In probation .* and Overtime asked for, in minutes .*60\) or Department .* An item that no longer exists/)).toBeInTheDocument();
    expect(screen.queryByText(/dead/)).not.toBeInTheDocument();
  });

  it('shows what the server refused at the row and the field it names', async () => {
    const refuse = http.put('*/v1/approvals/chains/:id', () =>
      HttpResponse.json(
        { error: { code: 'VALIDATION_FAILED', message_key: 'errors.validation', correlation_id: 'c', details: [{ field: 'condition.all[1].value', code: 'INVALID_VALUE' }] } },
        { status: 422 },
      ),
    );
    const api = mockApi([refuse]);
    api.chain.condition = {
      all: [
        { field: 'employee.in_probation', op: 'eq', value: true },
        { field: 'employee.service_months', op: 'gte', value: 12 },
      ],
    } as never;
    const { user, dialog } = await openChain(api);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await within(dialog.getByRole('group', { name: 'Condition 2' })).findByText(en.rd.cond.refused.value)).toBeInTheDocument();
    expect(within(dialog.getByRole('group', { name: 'Condition 1' })).queryByLabelText('Value')).not.toBeInTheDocument();
  });

  it('still opens and saves a path when the list of fields cannot be read', async () => {
    const api = mockApi([http.get('*/v1/approvals/request-types/:id/condition-facts', () => HttpResponse.json({}, { status: 500 }))]);
    const condition = { all: [{ field: 'employee.service_months', op: 'gte', value: 12 }] };
    api.chain.condition = structuredClone(condition) as never;
    const { user, dialog, save } = await openChain(api);
    expect(dialog.getByText(new RegExp(en.rd.cond.list_failed.slice(0, 20)))).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Path name/), ' 2');
    await save();
    expect(api.chain.condition).toEqual(condition);
  });
});

describe('the steps of a path', () => {
  it('hands a late step to a named person, and keeps him on the next edit', async () => {
    const api = mockApi();
    api.chain.steps = [{ ...api.chain.steps[0]!, sla_days: 3, on_timeout: 'REASSIGN', reassign_to_membership_id: MOCK_COLLEAGUE }];
    const { user, dialog, save } = await openChain(api);
    await user.type(dialog.getByLabelText(/^Path name/), ' 2');
    await save();
    expect(api.chain.steps[0]).toMatchObject({ on_timeout: 'REASSIGN', reassign_to_membership_id: MOCK_COLLEAGUE });
    expect(MOCK_COLLEAGUE).not.toBe(MOCK_ME);
  });

  it('asks who takes it', async () => {
    const api = mockApi();
    const { user, dialog } = await openChain(api);
    await user.selectOptions(dialog.getAllByLabelText('If overdue')[0]!, 'REASSIGN');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('This field is required.')).toBeInTheDocument();
  });

  it('moves a step dropped on another one', async () => {
    const api = mockApi();
    const [step] = api.chain.steps;
    api.chain.steps = [{ ...step!, sla_days: 1 }, { ...step!, sla_days: 2 }, { ...step!, sla_days: 3 }];
    const { dialog, save } = await openChain(api);
    const group = (n: number) => dialog.getByRole('group', { name: `Step ${n}` });
    fireEvent.dragStart(group(3).querySelector('[data-drag-step]')!, { dataTransfer: { setData: () => {}, effectAllowed: '' } });
    fireEvent.drop(group(1).closest('li')!);
    await save();
    expect(api.chain.steps.map((candidate) => candidate.sla_days)).toEqual([3, 1, 2]);
  });
});

describe('the words of the catalogue', () => {
  const at = (words: unknown, key: string) => key.split('.').reduce<unknown>((node, part) => (node as Record<string, unknown> | undefined)?.[part], words);

  it.each(Object.keys(BUILTIN_FACTS))('names every fact and code it offers in both languages: %s', (code) => {
    const type = { code, module: code === 'leave' ? 'leave' : code === 'letter' ? 'letters' : 'time' };
    const kind = factKindOf(type);
    const offered = offeredFacts(kind, conditionFacts(type, []).facts);
    for (const fact of [...offered.employee, ...offered.request]) {
      const keys = [factNameKey(kind, fact), ...fact.options.filter((option) => !option.label_ar || !option.label_en).map((option) => codeNameKey(kind, fact, option.code))];
      for (const key of keys) {
        expect(key, `${fact.field} ${JSON.stringify(fact.options)}`).not.toBeNull();
        for (const words of [ar, en]) expect(typeof at(words, key!), key!).toBe('string');
      }
    }
  });
});
