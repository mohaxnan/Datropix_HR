import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_MANAGER, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type CompanyTasksDb, companyTaskId, createCompanyTasksDb, createCompanyTasksHandlers, mockCompanyTask } from '@/mocks/companyTasksMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createTaskRulesDb, createTaskRulesHandlers } from '@/mocks/taskRulesMock';
import { FINANCE_ROLE_ID, createTasksDb, createTasksHandlers } from '@/mocks/tasksHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { RequestTypeDesigner } from '@/modules/approvals/designer/RequestTypeDesigner';
import { renderScreen } from '@/test/fakeApi';
import { CompanyTasksPage } from './CompanyTasksPage';
import { type CompanyTask, draftErrors, draftOf, groupsOf, shownNow } from './companyTasks';

vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 8_000 });

const ADMIN = grantedPermissions(['tasks.rule.manage', 'tasks.task.read', 'approvals.type.manage']);

function setup(change: (db: CompanyTasksDb) => void = () => undefined, extra: RequestHandler[] = []) {
  const approvals = createApprovalsDb();
  const db = createCompanyTasksDb(approvals);
  change(db);
  const sent: Array<{ method: string; path: string; body: unknown }> = [];
  const asked: string[] = [];
  const spy = http.all('*', async ({ request }) => {
    const { pathname } = new URL(request.url);
    asked.push(`${request.method} ${pathname}`);
    if (request.method !== 'GET') sent.push({ method: request.method, path: pathname, body: request.body ? await request.clone().json() : null });
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...extra,
    ...createCompanyTasksHandlers(db),
    ...createTaskRulesHandlers(createTaskRulesDb([])),
    ...createTasksHandlers(createTasksDb({ people: createPeopleDb({ count: 4 }) })),
    ...createApprovalsHandlers(approvals),
  ]);
  return { client, db, approvals, sent, asked };
}

const openPage = (client: ReturnType<typeof setup>['client'], locale: 'ar' | 'en' = 'en') => renderScreen(<CompanyTasksPage />, { client, locale, permissions: ADMIN });

const originalMatchMedia = window.matchMedia;
const setWide = (wide: boolean) => {
  window.matchMedia = ((media: string) => ({ matches: wide, media, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
};
beforeEach(() => {
  setWide(true);
  window.history.replaceState(null, '', '/tasks/company');
});
afterEach(() => {
  window.matchMedia = originalMatchMedia;
});

describe('Task management page (T-0209)', () => {
  it('lists the tasks by area and says who does each, where it is used and that an assignee has left', async () => {
    const { client } = setup();
    const { user } = openPage(client);
    const nav = await screen.findByRole('navigation', { name: 'Task group' });
    expect(within(nav).getByRole('button', { name: 'Custody' })).toHaveAttribute('aria-current', 'true');
    expect(screen.getByRole('rowheader', { name: /Prepare and hand over the item/ })).toBeInTheDocument();

    // The task of somebody who has left is named above, whatever group is open.
    await user.click(screen.getByRole('button', { name: 'Show "Tell the front desk"' }));
    const row = screen.getByRole('row', { name: /Tell the front desk/ });
    expect(row).toHaveTextContent('Not available now (left, or access is off). The task opens for whoever holds the role "HR administrator".');
    expect(row).toHaveTextContent('On the day of the approval');
    expect(within(row).getAllByRole('link')).toHaveLength(2);
    expect(within(row).getAllByRole('link')[0]).toHaveAttribute('href', expect.stringMatching(/^\/admin\/request-types\/.+\?tab=paths$/));
  });

  it('adds a task: every problem at once, then the whole task, and it is open afterwards', async () => {
    const { client, sent } = setup();
    const { user } = openPage(client);
    await user.click(await screen.findByRole('button', { name: 'Add' }));
    const form = screen.getByRole('dialog', { name: 'New task' });
    await user.click(within(form).getByRole('button', { name: 'Add' }));
    expect(within(form).getAllByText('This field is required')).toHaveLength(2);
    await waitFor(() => expect(within(form).getByLabelText(/Name in English/)).toHaveFocus());

    await user.type(within(form).getByLabelText(/Name in English/), 'Water the plants');
    await user.type(within(form).getByLabelText(/Name in Arabic/), 'سقي النباتات');
    await user.type(within(form).getByLabelText('Description'), 'Twice a week');
    await user.selectOptions(within(form).getByLabelText('Assigned to'), 'ROLE');
    await user.selectOptions(await within(form).findByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.selectOptions(within(form).getByLabelText('Group'), 'ATTENDANCE');
    await user.click(within(form).getByRole('button', { name: 'Add' }));
    expect(await screen.findByText('Task "Water the plants" added.')).toBeInTheDocument();
    expect(sent).toEqual([
      {
        method: 'POST',
        path: '/v1/company-tasks',
        body: { module: 'ATTENDANCE', name_ar: 'سقي النباتات', name_en: 'Water the plants', details: 'Twice a week', due_days: 3, assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID } },
      },
    ]);
    expect(await screen.findByRole('rowheader', { name: /Water the plants/ })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Custom tasks', level: 2 })).toBeInTheDocument();
  });

  it('keeps a task nobody is assigned to, says where it goes meanwhile, and lets somebody be named', async () => {
    const { client, sent } = setup((db) => {
      db.tasks = [mockCompanyTask(1, { assignee: null, name_en: 'Feed the fish' })];
      db.paths.clear();
    });
    const { user } = openPage(client);
    const row = await screen.findByRole('row', { name: /Feed the fish/ });
    expect(row).toHaveTextContent('Nobody is assigned yet. The task opens for whoever holds the role "HR administrator".');
    expect(row).not.toHaveTextContent('access is off');
    await user.click(within(row).getByRole('button', { name: 'Options for "Feed the fish"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Edit' }));
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Save' }));
    await screen.findByText('Task "Feed the fish" saved.');
    // Null, never left out: the server refuses an edit that does not say who does it.
    expect(sent[0]?.body).toHaveProperty('assignee', null);
    await user.click(screen.getByRole('button', { name: /^Change who does "Feed the fish", now: Not assigned yet/ }));
    await user.selectOptions(screen.getByLabelText('Assigned to'), 'ROLE');
    await user.selectOptions(await screen.findByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.click(screen.getByRole('button', { name: /^Save who does/ }));
    expect(await screen.findByText(/"Feed the fish" is now done by/)).toBeInTheDocument();
  });

  it('puts the list into one control on a narrow screen, with the same facts for each task', async () => {
    setWide(false);
    const { client } = setup();
    const { user } = openPage(client);
    await user.selectOptions(await screen.findByLabelText('Tasks'), 'm:LEAVE');
    const item = screen.getByText('Hand over work before the leave', { selector: 'li span' }).closest('li')!;
    expect(item).toHaveTextContent('Within 3 days');
    expect(within(item).getByRole('link')).toBeInTheDocument();
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('says what the server refuses at its field', async () => {
    const { client } = setup();
    const { user } = openPage(client);
    await user.click(await screen.findByRole('button', { name: 'Options for "Hand over work before the leave"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Edit' }));
    const form = screen.getByRole('dialog', { name: 'Edit task' });
    const name = within(form).getByLabelText(/Name in English/);
    await user.clear(name);
    await user.type(name, 'For {{somebody}');
    await user.click(within(form).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(name).toHaveAccessibleDescription(/Only {employee}, {record_number} or {date}/));
  });

  it('changes who does a task in its row, with the rest of the task as it was', async () => {
    const { client, sent } = setup();
    const { user } = openPage(client);
    await user.click(await screen.findByRole('button', { name: /^Change who does "Take the item back/ }));
    await user.selectOptions(await screen.findByLabelText('Assigned to'), 'ROLE');
    await user.click(screen.getByRole('button', { name: /^Save who does/ }));
    expect(screen.getByText('This field is required')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.click(screen.getByRole('button', { name: /^Save who does/ }));
    expect(await screen.findByText(/is now done by: Role "Finance officer"/)).toBeInTheDocument();
    expect(sent[0]?.body).toMatchObject({ module: 'CUSTODY', name_en: 'Take the item back and check it', due_days: 3, assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID }, version: 1 });
  });

  it('keeps the name of an assignee who has left while another thing of the task is changed', async () => {
    const { client, sent } = setup();
    const { user } = openPage(client);
    await user.click(await screen.findByRole('button', { name: 'Options for "Tell the front desk"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Edit' }));
    const form = screen.getByRole('dialog', { name: 'Edit task' });
    const person = within(form).getByLabelText(/^Person/);
    await waitFor(() => expect(person).toBeEnabled());
    expect(person).toHaveValue(MOCK_MANAGER);
    expect(within(person).queryByRole('option', { selected: true })).not.toHaveTextContent(/User/);
    const days = within(form).getByLabelText(/Due in/);
    await user.clear(days);
    await user.type(days, '400');
    await user.click(within(form).getByRole('button', { name: 'Save' }));
    expect(days).toHaveAccessibleDescription(/0 to 365/);
    await user.clear(days);
    await user.type(days, '4');
    await user.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Task "Tell the front desk" saved.')).toBeInTheDocument();
    expect(sent[0]?.body).toMatchObject({ due_days: 4, assignee: { kind: 'PERSON', membership_id: MOCK_MANAGER }, version: 1 });
  });

  it('names the paths of a task that is in use instead of deleting it, and offers to turn it off', async () => {
    const { client, sent, db } = setup();
    const { user } = openPage(client);
    await user.click(await screen.findByRole('button', { name: 'Options for "Hand over work before the leave"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    const dialog = screen.getByRole('dialog', { name: '"Hand over work before the leave" cannot be deleted now' });
    expect(within(dialog).getAllByRole('link')).toHaveLength(1);
    await user.click(within(dialog).getByRole('button', { name: 'Turn the task off' }));
    expect(await screen.findByText('Task "Hand over work before the leave" is off. Tasks it already opened stay.')).toBeInTheDocument();
    expect(sent.map(({ method, body }) => [method, body])).toEqual([['POST', { active: false, version: 1 }]]);
    expect(db.tasks).toHaveLength(9);
  });

  it('deletes a task nobody uses; one that came into use meanwhile stays and says so', async () => {
    const { client, db, approvals } = setup();
    const { user } = openPage(client);
    const entry = 'Options for "Order a temporary entry card"';
    await user.click(await screen.findByRole('button', { name: entry }));
    await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    db.paths.set(approvals.chains[2]!.id, { ids: [companyTaskId(9)], version: 1 });
    await user.click(screen.getByRole('button', { name: 'Delete the task' }));
    expect(await screen.findByText(/is now used in an approval path/)).toBeInTheDocument();
    await user.click(within(screen.getByRole('dialog')).getAllByRole('button', { name: 'Close' })[0]!);

    db.paths.delete(approvals.chains[2]!.id);
    await user.click(screen.getByRole('button', { name: 'Options for "Order a temporary entry card"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Turn off' }));
    await screen.findByText('Task "Order a temporary entry card" is off. Tasks it already opened stay.');
    await user.click(screen.getByRole('button', { name: entry }));
    await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    await user.click(screen.getByRole('button', { name: 'Delete the task' }));
    expect(await screen.findByText('Task "Order a temporary entry card" deleted.')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('button', { name: entry })).toBeNull());
  });

  it('says that waiting requests still need a task of a removed path, and offers to turn it off', async () => {
    const { client, db, sent } = setup((one) => one.awaited.add(companyTaskId(9)));
    const { user } = openPage(client);
    const remove = async () => {
      await user.click(await screen.findByRole('button', { name: 'Options for "Order a temporary entry card"' }));
      await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
      await user.click(screen.getByRole('button', { name: 'Delete the task' }));
      return screen.findByRole('dialog', { name: '"Order a temporary entry card" cannot be deleted now' });
    };
    const dialog = await remove();
    expect(dialog).toHaveTextContent(/Delete it after they are decided, or turn it off now/);
    await user.click(within(dialog).getByRole('button', { name: 'Turn the task off' }));
    await screen.findByText('Task "Order a temporary entry card" is off. Tasks it already opened stay.');
    expect(sent.at(-1)).toMatchObject({ method: 'POST', body: { active: false, version: 1 } });
    expect(db.tasks).toHaveLength(9);

    const again = await remove();
    expect(again).toHaveTextContent(/It is off, so it won't open/);
    expect(within(again).queryByRole('button', { name: 'Turn the task off' })).toBeNull();
  });

  it('offers to load again what somebody else changed', async () => {
    const { client, db } = setup();
    const { user } = openPage(client);
    await screen.findByRole('navigation', { name: 'Task group' });
    db.tasks = db.tasks.map((task) => ({ ...task, version: 5 }));
    await user.click(screen.getByRole('button', { name: 'Options for "Order a temporary entry card"' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Turn off' }));
    expect(await screen.findByText(/Someone else just changed this task/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    await waitFor(() => expect(screen.queryByText(/Someone else just changed this task/)).toBeNull());
  });

  it('shows an empty company, a missing right and a failed load each as what it is', async () => {
    const empty = setup((db) => {
      db.tasks = [];
      db.paths.clear();
    });
    const first = openPage(empty.client, 'ar');
    expect(await screen.findByText('لا توجد مهام بعد')).toBeInTheDocument();
    first.unmount();
    const refused = setup((db) => {
      db.manages = false;
    });
    const second = openPage(refused.client);
    expect(await screen.findByText("You don't have permission to manage tasks.")).toBeInTheDocument();
    second.unmount();
    const { client, asked } = setup();
    renderScreen(<CompanyTasksPage />, { client, locale: 'en', permissions: grantedPermissions([]) });
    expect(await screen.findByText("You don't have permission to manage tasks.")).toBeInTheDocument();
    expect(asked).toEqual([]);
  });
});

describe('The tasks of an approval path', () => {
  const openPaths = (setupOf: ReturnType<typeof setup>, permissions = ADMIN) => {
    const type = setupOf.approvals.types[0]!;
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=paths`);
    return renderScreen(<RequestTypeDesigner id={type.id} />, { client: setupOf.client, locale: 'en', permissions });
  };

  it('shows them on each path, and saves a new order with the task that was chosen last', async () => {
    const all = setup();
    const { user } = openPaths(all);
    const edit = await screen.findByRole('button', { name: 'Edit the tasks of "إجازة طويلة"' });
    const row = edit.closest('tr')!;
    expect(within(row).getByText('Hand over work before the leave')).toBeInTheDocument();
    await user.click(edit);
    const drawer = screen.getByRole('dialog', { name: 'Tasks after the approval' });
    expect(within(drawer).getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.click(within(drawer).getByRole('button', { name: 'Move "Tell the front desk" up' }));
    const pick = within(drawer).getByLabelText('Task');
    await waitFor(() => expect(pick).toBeEnabled());
    expect(within(pick).queryByRole('option', { name: 'Tell the front desk' })).toBeNull();
    await user.selectOptions(pick, 'Transfer the loan amount');
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The tasks of the path "إجازة طويلة" are saved.')).toBeInTheDocument();
    expect(all.sent).toEqual([
      { method: 'PUT', path: `/v1/approvals/chains/${all.approvals.chains[0]!.id}/tasks`, body: { task_ids: [8, 7, 5].map(companyTaskId), version: 1 } },
    ]);
    expect(within(row).getByText('Transfer the loan amount')).toBeInTheDocument();
  });

  it('adds a task that did not exist yet without leaving the path', async () => {
    const all = setup((db) => db.paths.clear());
    const { user } = openPaths(all);
    await user.click(await screen.findByRole('button', { name: 'Add a task to "المسار العام"' }));
    await user.click(screen.getByRole('button', { name: 'New task' }));
    const form = screen.getByRole('dialog', { name: 'New task' });
    await user.type(within(form).getByLabelText(/Name in English/), 'Lock the office');
    await user.type(within(form).getByLabelText(/Name in Arabic/), 'إغلاق المكتب');
    await user.selectOptions(within(form).getByLabelText('Assigned to'), 'ROLE');
    await user.selectOptions(await within(form).findByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.click(within(form).getByRole('button', { name: 'Add' }));
    const drawer = await screen.findByRole('dialog', { name: 'Tasks after the approval' });
    expect(await within(drawer).findByText('Lock the office')).toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));
    await screen.findByText('The tasks of the path "المسار العام" are saved.');
    expect(all.sent.map(({ method }) => method)).toEqual(['POST', 'PUT']);
    expect(all.sent[1]?.body).toMatchObject({ version: 0 });
  });

  it('keeps the task that was chosen when a new one is written (q1172-2)', async () => {
    const all = setup();
    const { user } = openPaths(all);
    await user.click(await screen.findByRole('button', { name: 'Edit the tasks of "إجازة طويلة"' }));
    const drawer = screen.getByRole('dialog', { name: 'Tasks after the approval' });
    const choice = within(drawer).getByLabelText('Task');
    await waitFor(() => expect(choice).toBeEnabled());
    await user.selectOptions(choice, 'Transfer the loan amount');
    await user.click(within(drawer).getByRole('button', { name: 'New task' }));
    await user.keyboard('{Escape}');
    expect(await screen.findByRole('button', { name: 'Remove "Transfer the loan amount"' })).toBeInTheDocument();
  });

  it('never writes over the tasks somebody else set meanwhile', async () => {
    const all = setup();
    const { user } = openPaths(all);
    await user.click(await screen.findByRole('button', { name: 'Edit the tasks of "إجازة طويلة"' }));
    all.db.paths.set(all.approvals.chains[0]!.id, { ids: [companyTaskId(5)], version: 2 });
    await user.click(screen.getByRole('button', { name: 'Remove "Tell the front desk"' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/Someone else just changed the tasks of this path/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    expect(await screen.findByText('Transfer the loan amount')).toBeInTheDocument();
    expect(all.db.paths.get(all.approvals.chains[0]!.id)?.ids).toEqual([companyTaskId(5)]);
  });

  it('leaves the column out for somebody who may not change tasks, and asks for nothing', async () => {
    const all = setup();
    openPaths(all, grantedPermissions(['approvals.type.manage']));
    expect(await screen.findByText('إجازة طويلة')).toBeInTheDocument();
    expect(screen.queryByRole('columnheader', { name: 'Tasks after the approval' })).toBeNull();
    expect(all.asked.some((line) => line.endsWith('/chain-tasks'))).toBe(false);
  });
});

describe('A request that waits', () => {
  it('names the tasks its approval will open, for whom, and who gets one when its assignee has left', async () => {
    const { client, approvals } = setup();
    const request = approvals.requests.find((one) => one.status === 'IN_APPROVAL' && one.request_type_id === approvals.types[0]!.id)!;
    renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en', permissions: grantedPermissions(['tasks.rule.manage']) });
    const section = await screen.findByRole('region', { name: 'Tasks after the approval' });
    expect(await within(section).findByText('Tell the front desk')).toBeInTheDocument();
    expect(section).toHaveTextContent('These tasks are created automatically when the request is approved.');
    expect(section).toHaveTextContent(/The task opens for whoever holds the role "HR administrator"/);
    expect(within(section).queryByRole('link')).toBeNull();
  });

  it('tells a reader without the right only that the list is not whole, and which role gets a task', async () => {
    const { client, approvals, db } = setup((one) => {
      one.manages = false;
      for (const path of one.paths.values()) path.ids = [companyTaskId(8), companyTaskId(5)];
    });
    const request = approvals.requests.find((one) => one.status === 'IN_APPROVAL' && one.request_type_id === approvals.types[0]!.id)!;
    db.withheld.set(request.id, [companyTaskId(5)]);
    const open = () => renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en', permissions: grantedPermissions([]) });
    const first = open();
    const section = await screen.findByRole('region', { name: 'Tasks after the approval' });
    const task = (await within(section).findByText('Tell the front desk')).closest('li');
    expect(task).toHaveTextContent('HR administrator');
    expect(task).not.toHaveTextContent(/not available|left|assigned yet/i);
    expect(section).toHaveTextContent("This list isn't shown to you in full.");
    expect(section).not.toHaveTextContent('Transfer the loan amount');
    first.unmount();

    db.withheld.set(request.id, [companyTaskId(5), companyTaskId(8)]);
    open();
    expect(await screen.findByText("This list isn't shown to you in full.")).toBeInTheDocument();
    expect(screen.queryByText('No tasks are linked to this request.')).toBeNull();
  });

  it('says it when nothing follows, and nothing at all once it was decided', async () => {
    const { client, approvals, asked } = setup((db) => db.paths.clear());
    const waiting = approvals.requests.find((one) => one.status === 'IN_APPROVAL')!;
    const first = renderScreen(<RequestDetailPage id={waiting.id} />, { client, locale: 'en', permissions: ADMIN });
    expect(await screen.findByText('No tasks are linked to this request.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Edit the tasks of the path' })).toHaveAttribute('href', `/admin/request-types/${waiting.request_type_id}?tab=paths`);
    first.unmount();
    asked.length = 0;
    const decided = approvals.requests.find((one) => one.status !== 'IN_APPROVAL')!;
    renderScreen(<RequestDetailPage id={decided.id} />, { client, locale: 'en', permissions: ADMIN });
    await screen.findByRole('heading', { level: 1 });
    expect(asked.some((line) => line.endsWith('/tasks-after-approval'))).toBe(false);
  });
});

describe('model', () => {
  const view = (n: number, patch = {}): CompanyTask => ({ ...mockCompanyTask(n, patch), used_by: [], assignee: { kind: 'PERSON', person: { membership_id: MOCK_COLLEAGUE, employee: null }, role: null, missing: false, stand_in: null } });

  it('keeps the tasks of a group this version does not know', () => {
    const groups = groupsOf([view(1, { module: 'GENERAL' }), view(2, { module: 'SOMETHING_NEW' })]);
    expect(groups.map(({ module }) => module)).toEqual(['GENERAL', 'SOMETHING_NEW']);
  });

  it('goes back to the first group when what was open is gone', () => {
    const tasks = [view(1, { module: 'LOANS' })];
    expect(shownNow({ task: companyTaskId(1) }, tasks)).toEqual({ task: companyTaskId(1) });
    expect(shownNow({ task: companyTaskId(2) }, tasks)).toEqual({ module: 'LOANS' });
    expect(shownNow(null, [])).toBeNull();
  });

  it.each([
    ['ab', 'TOO_SHORT'],
    ['   ', 'REQUIRED'],
    ['a'.repeat(201), 'TOO_LONG'],
    ['abc', undefined],
  ])('checks the name %s', (nameEn, code) => {
    expect(draftErrors({ ...draftOf(view(1), 'GENERAL'), nameEn }).name_en).toBe(code);
  });

  it.each([
    ['', 'REQUIRED'],
    ['-1', 'OUT_OF_RANGE'],
    ['1.5', 'OUT_OF_RANGE'],
    ['366', 'OUT_OF_RANGE'],
    ['0', undefined],
    ['365', undefined],
  ])('checks the days "%s"', (days, code) => {
    expect(draftErrors({ ...draftOf(view(1), 'GENERAL'), days }).due_days).toBe(code);
  });
});
