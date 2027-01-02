import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { linkGroupsToApprovals } from '@/mocks/groupsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { RequestTypeDesigner } from '@/modules/approvals/designer/RequestTypeDesigner';
import { renderScreen } from '@/test/fakeApi';
import { GroupRoutePage } from './GroupEditorPage';
import { GroupsPage } from './GroupsPage';
import type { GroupUse } from './groupsApi';

configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);

/** People + approvals mocks joined like the app's (`/uses` knows the request types). */
function mockApi() {
  const people = createPeopleDb({ count: 12 });
  const approvals = createApprovalsDb({ withRequests: false });
  linkGroupsToApprovals(people.groups, approvals);
  const writes: URL[] = [];
  const spy = http.put('*/v1/people/groups/:id', ({ request }) => {
    writes.push(new URL(request.url));
    return undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(people), ...createApprovalsHandlers(approvals)]);
  return { people, approvals, client, writes };
}

function at(path: string) {
  window.history.replaceState(null, '', path);
}

function render(ui: ReactElement, api: ReturnType<typeof mockApi>, permissions: Permissions = HR) {
  return renderScreen(ui, { client: api.client, permissions, locale: 'en' });
}

const chooseDelete = async (user: ReturnType<typeof render>['user'], name: string) => {
  await user.click(await screen.findByRole('button', { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
};

const preview = () => within(screen.getByRole('region', { name: 'Who it holds today' }));
/** Waits for the page, then for this text in the preview. */
const inPreview = async (text: string | RegExp) => within(await screen.findByRole('region', { name: 'Who it holds today' })).findByText(text);

beforeEach(() => at('/'));

// Screens with many options and a debounced preview: slower than the default 5 s on a busy machine.
vi.setConfig({ testTimeout: 30_000 });

describe('employee groups list (T-0172)', () => {
  it('lists each group with its kind, members today and manager; warns on a group that holds nobody', async () => {
    const api = mockApi();
    api.people.groups.groups.push({ ...structuredClone(api.people.groups.groups[1]!), id: '0f700000-0000-4000-8000-000000000099', name_ar: 'فارغة', name_en: 'Empty one', people: [] });
    render(<GroupsPage />, api);
    const card = async (name: string) => within((await screen.findByRole('link', { name })).closest('li')!);
    const safety = await card('Safety committee');
    expect(safety.getByText('List of names')).toBeInTheDocument();
    expect(safety.getByText('Employees (2)')).toBeInTheDocument();
    expect(safety.getByRole('link', { name: 'View details Safety committee' })).toHaveAttribute('href', `/people/groups/${api.people.groups.groups[1]!.id}`);
    expect(safety.getByRole('link', { name: 'Add member Safety committee' })).toHaveAttribute('href', `/people/groups/${api.people.groups.groups[1]!.id}?part=people`);
    expect(await safety.findByText('Not used')).toBeInTheDocument();
    expect(safety.getByText('No manager')).toBeInTheDocument();
    const operations = await card('Operations past probation');
    expect(operations.getByText('By rules')).toBeInTheDocument();
    expect(operations.getByText(new RegExp(api.people.employees[0]!.full_name_en))).toBeInTheDocument();
    expect(operations.getByText('and 1 more manager')).toHaveAttribute('title', api.people.employees[1]!.full_name_en);
    expect(screen.getByText('Results: 3 of 3')).toBeInTheDocument();
    const empty = await card('Empty one');
    expect(empty.getByText('Employees (0)')).toBeInTheDocument();
    expect(empty.getByText('Holds nobody today')).toBeInTheDocument();
  });

  it('refuses to delete a group in use and says where it is used; deletes one that is not', async () => {
    const api = mockApi();
    const [operations] = api.people.groups.groups;
    const type = api.approvals.types[0]!;
    type.audience = { group_ids: [operations!.id] };
    const { user } = render(<GroupsPage />, api);
    await chooseDelete(user, 'Operations past probation');
    let dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/It cannot be deleted because it is in use/)).toBeInTheDocument();
    expect(dialog.getByRole('link', { name: type.name_en })).toHaveAttribute('href', `/admin/request-types/${type.id}?tab=audience`);
    expect(dialog.queryByRole('button', { name: 'Delete group' })).not.toBeInTheDocument();
    await user.click(dialog.getAllByRole('button', { name: 'Close' })[0]!);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    await chooseDelete(user, 'Safety committee');
    dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText('No setting uses it, so it can be deleted.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Delete group' }));
    expect(await screen.findByText('Group deleted.')).toBeInTheDocument();
    expect(api.people.groups.groups.map((group) => group.id)).toEqual([operations!.id]);
  });

  it('says in words that a leave type, an attendance policy or a violation names it, and opens the page where it is changed', async () => {
    const api = mockApi();
    const id = '70000000-0000-4000-8000-0000000000a1';
    const use = { id, name_ar: 'سياسة' } as const;
    api.people.groups.usesOf = () => [
      { ...use, kind: 'LEAVE_TYPE_AUDIENCE', name_en: 'Study leave', code: null },
      { ...use, kind: 'TIME_POLICY_TARGET', name_en: 'Field hours', code: 'OVERTIME' },
      { ...use, kind: 'TIME_POLICY_TARGET', id: `${id.slice(0, -1)}2`, name_en: 'Field places', code: 'PUNCH_LOCATION' },
      { ...use, kind: 'VIOLATION_RULE_AUDIENCE', name_en: 'Late arrival', code: null },
    ];
    const { user } = render(<GroupsPage />, api);
    await chooseDelete(user, 'Safety committee');
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/^Who can take the leave type/)).toBeInTheDocument();
    expect(dialog.getAllByText(/^Who the attendance policy covers/)).toHaveLength(2);
    expect(dialog.getByText(/^Who the violation applies to/)).toBeInTheDocument();
    const to = (name: string) => dialog.getByRole('link', { name }).getAttribute('href');
    expect(to('Study leave')).toBe('/admin/leave');
    expect(to('Field hours')).toBe('/admin/time/policies');
    expect(to('Field places')).toMatch(/policies/);
    expect(to('Late arrival')).toBe('/discipline/table');
  });

  it('a group named by a setting after the dialog opened: the server refusal (409 IN_USE) shows the uses', async () => {
    const api = mockApi();
    const safety = api.people.groups.groups[1]!;
    const { user } = render(<GroupsPage />, api);
    await chooseDelete(user, 'Safety committee');
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByText('No setting uses it, so it can be deleted.');
    api.approvals.types[0]!.audience = { group_ids: [safety.id] };
    await user.click(dialog.getByRole('button', { name: 'Delete group' }));
    expect(await dialog.findByText(/It cannot be deleted because it is in use/)).toBeInTheDocument();
    expect(api.people.groups.groups).toContain(safety);
  });

  it('finds a group by its name or its manager, orders by members, and says how many are shown', async () => {
    const api = mockApi();
    const { user } = render(<GroupsPage />, api);
    const names = () => screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent);
    await screen.findByRole('link', { name: 'Safety committee' });
    await user.type(screen.getByLabelText('Search by group or manager'), api.people.employees[1]!.employee_code);
    // The extra manager counts too.
    expect(names()).toEqual(['Operations past probation']);
    expect(screen.getByText('Results: 1 of 2')).toBeInTheDocument();
    await user.clear(screen.getByLabelText('Search by group or manager'));
    await user.type(screen.getByLabelText('Search by group or manager'), 'لجنه السلامه');
    expect(names()).toEqual(['Safety committee']);
    await user.type(screen.getByLabelText('Search by group or manager'), ' nobody');
    expect(screen.getByText('No group has this name or this manager.')).toBeInTheDocument();
    await user.clear(screen.getByLabelText('Search by group or manager'));
    await user.selectOptions(screen.getByLabelText('Sort by'), 'Fewest members');
    const least = names();
    await user.selectOptions(screen.getByLabelText('Sort by'), 'Most members');
    expect(names()).toEqual([...least].reverse());
  });

  it('says where each group is used, per kind, and links each setting to its own screen', async () => {
    const api = mockApi();
    const [operations] = api.people.groups.groups;
    const named = (kind: GroupUse['kind'], id: string, code: string | null = null) => ({ kind, id, code, name_ar: id, name_en: id });
    api.people.groups.usesOf = (id) =>
      id === operations!.id
        ? [named('REQUEST_TYPE_AUDIENCE', 'r1'), named('REQUEST_TYPE_AUDIENCE', 'r2'), named('APPROVAL_PATH_CONDITION', 'r3'), named('LEAVE_TYPE_AUDIENCE', 'l1'), named('TIME_POLICY_TARGET', 't1', 'EXCUSE'), named('TIME_POLICY_TARGET', 't2', 'PUNCH_LOCATION'), named('VIOLATION_RULE_AUDIENCE', 'v1')]
        : [];
    const { user } = render(<GroupsPage />, api);
    const row = within(await screen.findByRole('listitem', { name: 'Operations past probation' }));
    expect((await row.findByText('Request types')).textContent).toBe('Request types 2');
    expect(row.getByText('Violations')).toBeInTheDocument();
    await user.click(row.getByRole('button', { name: 'Where Operations past probation is used' }));
    const links = within(await screen.findByRole('dialog')).getAllByRole('link');
    expect(links.map((link) => link.getAttribute('href'))).toEqual([
      '/admin/request-types/r1?tab=audience',
      '/admin/request-types/r2?tab=audience',
      '/admin/request-types/r3?tab=paths',
      '/admin/leave',
      '/admin/time/policies?kind=EXCUSE',
      '/admin/time/punch-places?tab=policies',
      '/discipline/table',
    ]);
  });

  it('a list of uses that could not be read says so and can be asked again', async () => {
    const api = mockApi();
    let fail = true;
    const broken = http.get('*/v1/people/groups/:id/uses', () => (fail ? new HttpResponse(null, { status: 500 }) : undefined));
    const client = createMockApiClient([broken, ...createPeopleHandlers(api.people)]);
    const { user } = render(<GroupsPage />, { ...api, client });
    const row = within(await screen.findByRole('listitem', { name: 'Safety committee' }));
    expect(await row.findByText('Could not be read.')).toBeInTheDocument();
    fail = false;
    await user.click(row.getByRole('button', { name: 'Try again' }));
    expect(await row.findByText('Not used')).toBeInTheDocument();
  });

  it('a reader without the right to change sees no add, edit or delete', async () => {
    const api = mockApi();
    render(<GroupsPage />, api, grantedPermissions([PERMISSION.employeeRead]));
    await screen.findByRole('link', { name: 'Safety committee' });
    expect(screen.queryByRole('link', { name: 'New group' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Actions for/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /^Add member/ })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'View details Safety committee' })).toBeInTheDocument();
  });
});

describe('group editor', () => {
  it('opened from "Add member" it stands at the people of the group, ready to choose one', async () => {
    const api = mockApi();
    at(`/people/groups/${api.people.groups.groups[1]!.id}?part=people`);
    render(<GroupRoutePage />, api);
    expect(await screen.findByLabelText('Add an employee')).toHaveFocus();
  });

  it('builds a group by unit, shows who is in and why, adds a person by name and saves', async () => {
    const api = mockApi();
    at('/people/groups/new');
    const { user } = render(<GroupRoutePage />, api);
    await user.type(await screen.findByLabelText(/^Arabic name/), 'المالية');
    await user.type(screen.getByLabelText(/^English name/), 'Finance people');
    await user.selectOptions(screen.getByLabelText('Works in one of the units'), 'Finance');
    // Finance holds employees 1 and 6 (employee 11 has left).
    const [first, , , , , , sixth] = api.people.employees;
    const sara = api.people.employees[1]!;
    expect(await inPreview('Count: 2')).toBeInTheDocument();
    const row = (name: string) => within(preview().getByText(name).closest('li')!);
    expect(row(sara.full_name_en).getByText('Rule set 1')).toBeInTheDocument();
    expect(row(sixth!.full_name_en).getByText('Rule set 1')).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText('Add an employee'), `${first!.full_name_en} (${first!.employee_code})`);
    expect(await inPreview('Count: 3')).toBeInTheDocument();
    expect(row(first!.full_name_en).getByText('Added by name')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Create group' }));
    await waitFor(() => expect(window.location.pathname).toBe('/people/groups'));
    expect(window.location.search).toBe('?saved=1');
    const saved = api.people.groups.groups.find((group) => group.name_en === 'Finance people')!;
    expect(saved).toMatchObject({
      kind: 'DYNAMIC',
      rules: { include: [{ conditions: [{ field: 'ORG_UNIT', ids: ['0a000000-0000-4000-8000-000000000003'] }] }], exclude: [] },
      people: [{ employee_id: first!.id, mode: 'INCLUDE' }],
      version: 1,
    });
  });

  it('keeps, adds and removes the managers beside the main one', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    const [main, second, third] = api.people.employees;
    const label = (person: typeof main) => `${person!.full_name_en} (${person!.employee_code})`;
    at(`/people/groups/${group.id}`);
    const { user } = render(<GroupRoutePage />, api);
    const save = async () => {
      await user.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => expect(window.location.pathname).toBe('/people/groups'));
    };
    // The main manager is not offered beside himself.
    const picker = await screen.findByLabelText('Add another manager');
    await within(picker).findByRole('option', { name: label(third) });
    expect(within(picker).queryByRole('option', { name: label(main) })).not.toBeInTheDocument();
    await user.selectOptions(picker, label(third));
    await save();
    expect(group.extra_manager_ids).toEqual([second!.id, third!.id]);
  });

  it('needs a main manager beside others, and marks one who has left', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    at(`/people/groups/${group.id}`);
    const { user } = render(<GroupRoutePage />, api);
    const main = await screen.findByLabelText('Main manager (optional)');
    await within(main).findAllByRole('option');
    await user.selectOptions(main, '');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Choose the main manager, or remove the other managers.')).toBeInTheDocument();
    await user.selectOptions(main, api.people.employees[4]!.id);
    api.people.employees[1]!.status = 'INACTIVE';
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('A marked manager has left. Remove him.')).toBeInTheDocument();
    expect(group.version).toBe(1);
  });

  it('offers the first other manager only after the main one', async () => {
    const api = mockApi();
    at(`/people/groups/${api.people.groups.groups[1]!.id}`);
    const { user } = render(<GroupRoutePage />, api);
    const add = await screen.findByRole('button', { name: 'Add another manager' });
    expect(add).toBeDisabled();
    const main = screen.getByLabelText('Main manager (optional)');
    await within(main).findByRole('option', { name: new RegExp(api.people.employees[0]!.full_name_en) });
    await user.selectOptions(main, api.people.employees[0]!.id);
    await user.click(add);
    expect(screen.getByLabelText('Add another manager')).toBeInTheDocument();
  });

  it('builds a group from a company field and shows who is in', async () => {
    const api = mockApi();
    at('/people/groups/new');
    const { user } = render(<GroupRoutePage />, api);
    await user.selectOptions(await screen.findByLabelText('Condition 1'), 'A company field');
    await user.selectOptions(await screen.findByLabelText('The field'), 'Uniform size');
    await user.selectOptions(screen.getByLabelText('Its value is one of these'), 'Medium');
    expect(await inPreview('Count: 1')).toBeInTheDocument();
    expect(preview().getByText(api.people.employees[0]!.full_name_en)).toBeInTheDocument();
  });

  it('a list whose named members are all removed holds nobody, and says so', async () => {
    const api = mockApi();
    const safety = api.people.groups.groups[1]!;
    at(`/people/groups/${safety.id}`);
    const { user } = render(<GroupRoutePage />, api);
    expect(await inPreview('Count: 2')).toBeInTheDocument();
    const named = api.people.employees.filter((employee) => safety.people.some((person) => person.employee_id === employee.id));
    for (const person of named) await user.click(screen.getByRole('button', { name: `Remove ${person.full_name_en} (${person.employee_code})` }));
    expect(await inPreview('Count: 0')).toBeInTheDocument();
    expect(preview().getByText(/This group holds nobody today\. A setting that uses it applies to nobody, never to everybody\./)).toBeInTheDocument();
  });

  it('shows the field the server refused (path rules.include[0].conditions[0].ids NOT_FOUND)', async () => {
    const api = mockApi();
    at('/people/groups/new');
    const { user } = render(<GroupRoutePage />, api);
    await user.type(await screen.findByLabelText(/^Arabic name/), 'اختبار');
    await user.type(screen.getByLabelText(/^English name/), 'Test');
    await user.selectOptions(screen.getByLabelText('Works in one of the units'), 'Finance');
    await inPreview('Count: 2');
    // The unit is removed by someone else before the save.
    api.people.orgUnits = api.people.orgUnits.filter((unit) => unit.name_en !== 'Finance');
    await user.click(screen.getByRole('button', { name: 'Create group' }));
    const picker = await screen.findByLabelText('Works in one of the units');
    await waitFor(() => expect(picker).toHaveAttribute('aria-invalid', 'true'));
    expect(screen.getByText('It no longer exists. Remove it and choose from the list.')).toBeInTheDocument();
    expect(api.people.groups.groups.some((group) => group.name_en === 'Test')).toBe(false);
  });

  it('checks before sending: a set needs its values; a name already taken comes back on the name', async () => {
    const api = mockApi();
    at('/people/groups/new');
    const { user } = render(<GroupRoutePage />, api);
    await user.type(await screen.findByLabelText(/^Arabic name/), 'لجنة');
    await user.type(screen.getByLabelText(/^English name/), 'Safety committee');
    expect(await inPreview('Complete the marked conditions to see the members.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Create group' }));
    expect(await screen.findByText('Choose at least one (at most 50).')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Delete rule set 1' }));
    await user.click(screen.getByRole('button', { name: 'Create group' }));
    expect(await screen.findByText('A group already has this name. Choose another.')).toBeInTheDocument();
    expect(screen.getByLabelText(/^English name/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('sends the version it read; someone else’s change (409 STALE_VERSION) is never overwritten and can be reloaded', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    at(`/people/groups/${group.id}`);
    const { user } = render(<GroupRoutePage />, api);
    const description = await screen.findByLabelText(/^Description/);
    group.version += 1;
    group.name_en = 'Changed elsewhere';
    await user.type(description, ' مع إضافة');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Someone else changed this group after you opened it');
    expect(api.writes.at(-1)!.searchParams.get('expected_version')).toBe('1');
    expect(group.description).not.toContain('مع إضافة');

    await user.click(screen.getByRole('button', { name: 'Reload the group' }));
    expect(await screen.findByDisplayValue('Changed elsewhere')).toBeInTheDocument();
    // Nothing differs from what was read: nothing to save.
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.type(screen.getByLabelText(/^Description/), ' وأكثر');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(window.location.pathname).toBe('/people/groups'));
    expect(api.writes.at(-1)!.searchParams.get('expected_version')).toBe('2');
  });

  it('says where the group is used before a change', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    const type = api.approvals.types[0]!;
    type.audience = { group_ids: [group.id] };
    at(`/people/groups/${group.id}`);
    render(<GroupRoutePage />, api);
    expect(await screen.findByText('This group is used in:')).toBeInTheDocument();
    // The person left out by name is never listed, though his service length matches rule set 2.
    await inPreview(/^Count: /);
    expect(preview().queryByText(api.people.employees[3]!.full_name_en)).not.toBeInTheDocument();
    expect(within(preview().getByText(api.people.employees[0]!.full_name_en).closest('li')!).getByText(/^Rule set /)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: type.name_en })).toBeInTheDocument();
    expect(screen.getByText('A change you save applies there at once.')).toBeInTheDocument();
  });

  it('a reader who sees only his own people gets their names and is told the list is limited', async () => {
    const api = mockApi();
    const group = api.people.groups.groups[0]!;
    const mine = api.people.employees.slice(0, 3).map((employee) => employee.id);
    api.people.groups.reach = (id) => mine.includes(id);
    at(`/people/groups/${group.id}`);
    render(<GroupRoutePage />, api, grantedPermissions([PERMISSION.employeeRead]));
    expect(await inPreview('Only the employees you can see are listed and counted here. The group may hold others.')).toBeInTheDocument();
    const listed = within(preview().getByRole('list', { name: 'Members and why each one is in' })).getAllByRole('listitem');
    expect(listed.length).toBeLessThanOrEqual(3);
    expect(screen.getByText(/You can only view this group/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Save' })).not.toBeInTheDocument();
  });
});

describe('request designer: who may submit, by employee group', () => {
  it('writes Audience.group_ids and shows a group that no longer exists (400 NOT_FOUND)', async () => {
    const api = mockApi();
    const type = api.approvals.types.find((candidate) => candidate.name_en === 'Expense claim')!;
    const [operations, safety] = api.people.groups.groups;
    at(`/admin/request-types/${type.id}?tab=audience`);
    // The designer's own permissions are left to the server here (unknown = offered).
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('radio', { name: 'Employees matching rules' }));
    const groups = within(screen.getByRole('group', { name: 'Member of one of the employee groups' }));
    await user.click(await groups.findByRole('checkbox', { name: /Operations past probation/ }));
    await user.click(groups.getByRole('checkbox', { name: /Safety committee/ }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Who can submit was saved. It applies at once.')).toBeInTheDocument();
    expect(api.approvals.types.find((candidate) => candidate.id === type.id)!.audience.group_ids).toEqual([operations!.id, safety!.id]);

    // Someone deletes one of the groups; the screen still offers it until the next save.
    await user.click(groups.getByRole('checkbox', { name: /Operations past probation/ }));
    await user.click(groups.getByRole('checkbox', { name: /Operations past probation/ }));
    api.people.groups.groups = api.people.groups.groups.filter((group) => group.id !== safety!.id);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await groups.findByRole('alert')).toHaveTextContent('These groups no longer exist: Safety committee. Clear them, then save.');
  });
});
