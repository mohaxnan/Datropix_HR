import { configure, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { addMockSettlement, createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { type MockExitPlan, confirmMockExit, createExitPlansDb, createExitPlansHandlers, mockExitPlan, mockPlanLine } from '@/mocks/exitPlansMock';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTaskRulesDb, createTaskRulesHandlers } from '@/mocks/taskRulesMock';
import { FINANCE_ROLE_ID, createTasksDb, createTasksHandlers } from '@/mocks/tasksHandlers';
import { EosSettlementPage } from '@/modules/eos/EosSettlementPage';
import { renderScreen } from '@/test/fakeApi';
import { TaskRoutePage } from '../TaskRoutePage';
import { RulesPage } from '../admin/RulesPage';
import { ExitPlansPage } from './ExitPlansPage';

vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 8_000 });

const MANAGER = grantedPermissions(['tasks.rule.manage', 'tasks.task.read', 'people.employee.read', 'eos.settlement.read', 'eos.exit.read']);
const GROUP = '9a000000-0000-4000-8000-000000000001';

function setup(plans?: MockExitPlan[]) {
  const people = createPeopleDb({ count: 6 });
  const tasks = createTasksDb({ people });
  const rules = createTaskRulesDb();
  const eos = createEosDb({ loans: createLoansDb({ people }) });
  const db = createExitPlansDb({ people, plans });
  const sent: Array<{ method: string; path: string; body: unknown }> = [];
  const asked: string[] = [];
  const spy = http.all('*', async ({ request }) => {
    const url = new URL(request.url);
    if (request.method === 'GET') asked.push(url.pathname);
    else sent.push({ method: request.method, path: url.pathname, body: await request.clone().json().catch(() => null) });
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...createExitPlansHandlers(db),
    ...createTaskRulesHandlers(rules),
    ...createTasksHandlers(tasks),
    ...createEosHandlers(eos),
    ...createApprovalsHandlers(createApprovalsDb()),
    ...createPeopleHandlers(people),
  ]);
  return { client, db, people, tasks, rules, eos, sent, asked };
}

/** A confirmed exit of the fourth employee: its settlement, its case, the run of the plan that fitted him. */
function confirmExit(world: ReturnType<typeof setup>) {
  const leaver = world.people.employees[3]!;
  const settlement = addMockSettlement(world.eos, { employee_id: leaver.id, termination_type: 'RESIGNATION', last_working_day: world.people.today });
  const exitCase = confirmMockExit(world.db, world.rules, world.tasks, leaver.id, settlement.id);
  return { leaver, settlement, exitCase };
}

const PUBLISHED = { status: 'PUBLISHED', published_at: '2026-12-21T08:00:00Z' } as const;

beforeEach(() => window.history.replaceState(null, '', '/tasks/exit-plans'));

describe('Exit plans page (T-0258 S1)', () => {
  it('lists the plans in Arabic: state, default, who each applies to, its tasks, and when a change counts', async () => {
    const { client, people, db } = setup();
    db.plans = [
      mockExitPlan(1, { ...PUBLISHED, name_ar: 'الخطة العامة', is_default: true }),
      mockExitPlan(2, { name_ar: 'خطة بالاسم', audience: { include: [people.employees[1]!.id], exclude: [people.employees[2]!.id] } }),
      mockExitPlan(3, { status: 'ARCHIVED', name_ar: 'خطة قديمة' }),
    ];
    renderScreen(<ExitPlansPage />, { client, permissions: MANAGER });
    const general = await screen.findByRole('article', { name: 'الخطة العامة' });
    expect(screen.getByRole('heading', { level: 1, name: 'خطط إنهاء الخدمة' })).toBeInTheDocument();
    expect(within(general).getByText('منشورة')).toBeInTheDocument();
    expect(within(general).getByText('الخطة الافتراضية')).toBeInTheDocument();
    expect(within(general).getByText('كل الموظفين')).toBeInTheDocument();
    expect(within(general).getByText(/استلام عهد/)).toBeInTheDocument();
    expect(general).toHaveTextContent('منشورة: تُستخدم للحالات التي تُؤكَّد من الآن.');

    const named = screen.getByRole('article', { name: 'خطة بالاسم' });
    expect(within(named).getByText('مسودة')).toBeInTheDocument();
    expect(await within(named).findByText(`موظفون مسمَّون بالاسم فقط: ${people.employees[1]!.full_name_ar}`)).toBeInTheDocument();
    expect(within(named).getByText(`مستثنون بالاسم: ${people.employees[2]!.full_name_ar}`)).toBeInTheDocument();
    // A draft is published, never made the default; an archived plan is only restored or copied.
    expect(within(named).getByRole('button', { name: 'نشر الخطة «خطة بالاسم»' })).toBeInTheDocument();
    expect(within(named).queryByRole('button', { name: /الافتراضية/ })).toBeNull();
    const old = screen.getByRole('article', { name: 'خطة قديمة' });
    expect(within(old).queryByRole('button', { name: /تعديل/ })).toBeNull();
    expect(within(old).getByRole('button', { name: 'استعادة الخطة «خطة قديمة» كمسودة' })).toBeInTheDocument();

    const how = screen.getByRole('region', { name: 'كيف تُختار الخطة ومتى يسري التغيير' });
    expect(how).toHaveTextContent('النشر والتعديل وتغيير الخطة الافتراضية تسري على الحالات التي تُؤكَّد بعدها فقط.');
    expect(how).toHaveTextContent('الحالة المؤكَّدة من قبل تبقى على المهام التي فُتحت لها');
    expect(screen.queryByText(/لا توجد خطة افتراضية:/)).toBeNull();
  });

  it('says in English what the company is left with: nothing yet, nothing published, no default', async () => {
    const empty = setup([]);
    const first = renderScreen(<ExitPlansPage />, { client: empty.client, locale: 'en', permissions: MANAGER });
    expect(await screen.findByRole('heading', { name: 'No exit plans yet' })).toBeInTheDocument();
    expect(screen.getByText(/While no plan is published, no tasks open when an employee's exit is confirmed/)).toBeInTheDocument();
    first.unmount();

    const drafts = setup([mockExitPlan(1)]);
    const second = renderScreen(<ExitPlansPage />, { client: drafts.client, locale: 'en', permissions: MANAGER });
    expect(await screen.findByText(/No plan is published: no tasks will open/)).toBeInTheDocument();
    second.unmount();

    const noDefault = setup([mockExitPlan(1, { ...PUBLISHED })]);
    renderScreen(<ExitPlansPage />, { client: noDefault.client, locale: 'en', permissions: MANAGER });
    expect(await screen.findByText(/There is no default plan: an employee no published plan applies to gets no tasks/)).toBeInTheDocument();
  });

  it('creates a plan as a draft: only what the server takes on a plan line is offered, and the choice of people says its effect', async () => {
    const { client, sent, people } = setup();
    const { user } = renderScreen(<ExitPlansPage />, { client, locale: 'en', permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'New plan' }));
    const dialog = await screen.findByRole('dialog', { name: 'New exit plan' });
    expect(within(dialog).getByText('The plan is saved as a draft and is not used for any case until you publish it from the list.')).toBeInTheDocument();
    // No requester and no last approver; no "opens after", no condition, nobody told the result.
    expect(within(within(dialog).getByLabelText(/^For whom/)).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Whoever holds a role',
      'A specific person',
      "The employee's direct manager",
      'The employee concerned',
    ]);
    expect(within(dialog).queryByText('When does it open?')).toBeNull();
    expect(within(dialog).queryByRole('button', { name: /Add a task after/ })).toBeNull();
    expect(within(dialog).queryByText(/told the result/i)).toBeNull();
    expect(within(dialog).getByText('Counted from the day the case is confirmed; 0 means the same day.')).toBeInTheDocument();

    const named = within(dialog).getByRole('radio', { name: 'Employees I name' });
    expect(named).toHaveAccessibleDescription('Used only for the people you name; for them it comes before any plan by conditions or for everyone.');
    await user.click(named);
    await user.click(within(dialog).getByRole('button', { name: 'Save draft' }));
    expect(within(dialog).getByLabelText(/^Task title/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByText('Name at least one employee.')).toBeInTheDocument();
    expect(sent).toHaveLength(0);

    const who = within(dialog).getByRole('group', { name: 'The employees this plan is for' });
    await user.selectOptions(await within(who).findByLabelText(/^Employee/), people.employees[2]!.id);
    await user.click(within(who).getByRole('button', { name: 'Add to "The employees this plan is for"' }));
    await user.type(within(dialog).getByLabelText(/^Task title/), 'Collect the laptop of {{employee}');
    await user.selectOptions(within(dialog).getByLabelText(/^For whom/), 'SUBJECT_MANAGER');
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'خطة المبيعات');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Sales plan');
    await user.click(within(dialog).getByRole('button', { name: 'Save draft' }));

    expect(await screen.findByText('The plan "Sales plan" was saved as a draft. It is not used until you publish it.')).toBeInTheDocument();
    expect(sent[0]).toMatchObject({
      method: 'POST',
      path: '/v1/exit-plans',
      body: {
        name_ar: 'خطة المبيعات',
        name_en: 'Sales plan',
        audience: { include: [people.employees[2]!.id], exclude: [], legal_entity_ids: [], role_codes: [] },
        lines: [{ title: 'Collect the laptop of {employee}', assignee: { kind: 'SUBJECT_MANAGER' }, after: null, condition: null, result_to: [], due: { kind: 'AFTER_EVENT', days: 3 } }],
        version: null,
      },
    });
    expect(Object.keys(sent[0]!.body as object)).not.toEqual(expect.arrayContaining(['event_code', 'enabled', 'status']));
    const card = await screen.findByRole('article', { name: 'Sales plan' });
    expect(within(card).getByText('Draft')).toBeInTheDocument();
  });

  it('edits a published plan with its version and says the change reaches only cases confirmed afterwards', async () => {
    const { client, sent, db } = setup([mockExitPlan(1, { ...PUBLISHED, is_default: true, version: 7, lines: [mockPlanLine('استلام العهد', { blocks_settlement: true })] })]);
    const { user } = renderScreen(<ExitPlansPage />, { client, permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'تعديل الخطة «خطة 1»' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل خطة إنهاء الخدمة' });
    expect(
      within(dialog).getByText('هذه الخطة منشورة: يسري التعديل فور الحفظ على الحالات التي تُؤكَّد بعده. الحالات المؤكَّدة من قبل تبقى على مهامها كما هي.'),
    ).toBeInTheDocument();
    const name = within(dialog).getByLabelText(/^الاسم بالعربية/);
    await user.clear(name);
    await user.type(name, 'الخطة العامة');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ التعديل' }));
    expect(await screen.findByText(/حُفظت الخطة «الخطة العامة»\. يسري التعديل على الحالات التي تُؤكَّد من الآن/)).toBeInTheDocument();
    expect(sent[0]).toMatchObject({ method: 'PUT', path: `/v1/exit-plans/${db.plans[0]!.id}`, body: { name_ar: 'الخطة العامة', version: 7, lines: [{ blocks_settlement: true }] } });
    // Saving the content changes neither the state nor the default mark.
    expect(db.plans[0]).toMatchObject({ status: 'PUBLISHED', is_default: true, version: 8 });
  });

  it('publishes after saying what publishing does, then offers the default with what it replaces', async () => {
    const { client, sent, db } = setup([mockExitPlan(1, { ...PUBLISHED, name_en: 'General', is_default: true }), mockExitPlan(2, { name_en: 'Sales', version: 3 })]);
    const { user } = renderScreen(<ExitPlansPage />, { client, locale: 'en', permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'Publish the plan "Sales"' }));
    const ask = await screen.findByRole('dialog', { name: 'Publish the plan "Sales"?' });
    expect(ask).toHaveTextContent('Once published, the plan is used for every exit case confirmed from now on for an employee it applies to.');
    expect(ask).toHaveTextContent('Cases confirmed before publishing keep their tasks');
    expect(sent).toHaveLength(0);
    await user.click(within(ask).getByRole('button', { name: 'Publish the plan' }));
    expect(await screen.findByText('The plan "Sales" is published. It is used for the cases confirmed from now on.')).toBeInTheDocument();
    expect(sent[0]).toEqual({ method: 'POST', path: `/v1/exit-plans/${db.plans[1]!.id}/status`, body: { status: 'PUBLISHED', version: 3 } });

    await user.click(await screen.findByRole('button', { name: 'Make the plan "Sales" the default plan' }));
    const second = await screen.findByRole('dialog', { name: 'Make "Sales" the default plan?' });
    expect(second).toHaveTextContent('The current default plan "General" loses that mark and stays published.');
    await user.click(within(second).getByRole('button', { name: 'Make default' }));
    expect(await screen.findByText('"Sales" is now the default plan for the cases confirmed from now on.')).toBeInTheDocument();
    expect(sent[1]).toEqual({ method: 'POST', path: `/v1/exit-plans/${db.plans[1]!.id}/default`, body: { is_default: true, version: 4 } });
    await waitFor(() => expect(within(screen.getByRole('article', { name: 'General' })).queryByText('Default plan')).toBeNull());
    expect(within(screen.getByRole('article', { name: 'Sales' })).getByText('Default plan')).toBeInTheDocument();
  });

  it('taking the default plan back to draft warns that it loses the mark; duplicate, archive and restore tell what they did', async () => {
    const { client, sent, db } = setup([mockExitPlan(1, { ...PUBLISHED, is_default: true })]);
    const { user } = renderScreen(<ExitPlansPage />, { client, permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'إعادة الخطة «خطة 1» إلى مسودة' }));
    const ask = await screen.findByRole('dialog', { name: 'إعادة الخطة «خطة 1» إلى مسودة؟' });
    expect(ask).toHaveTextContent('لن تُستخدم الخطة للحالات التي تُؤكَّد من الآن. الحالات المؤكَّدة من قبل تبقى على مهامها المفتوحة.');
    expect(ask).toHaveTextContent('وهي الخطة الافتراضية الآن، فتفقد هذه الصفة');
    await user.click(within(ask).getByRole('button', { name: 'إعادة إلى مسودة' }));
    expect(await screen.findByText('أُعيدت الخطة «خطة 1» إلى مسودة. لن تُستخدم للحالات التي تُؤكَّد من الآن.')).toBeInTheDocument();
    expect(db.plans[0]).toMatchObject({ status: 'DRAFT', is_default: false });
    expect(await screen.findByText(/لا توجد خطة منشورة: لن تُفتح أي مهام/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'إنشاء نسخة من الخطة «خطة 1»' }));
    expect(await screen.findByText('أُنشئت المسودة «نسخة من خطة 1». عدّلها ثم انشرها لتُستخدم.')).toBeInTheDocument();
    expect(sent[1]).toMatchObject({ method: 'POST', path: `/v1/exit-plans/${db.plans[0]!.id}/duplicate` });

    await user.click(await screen.findByRole('button', { name: 'أرشفة الخطة «نسخة من خطة 1»' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'أرشفة الخطة «نسخة من خطة 1»؟' })).getByRole('button', { name: 'أرشفة الخطة' }));
    expect(await screen.findByText('أُرشفت الخطة «نسخة من خطة 1». لن تُستخدم بعد الآن.')).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'استعادة الخطة «نسخة من خطة 1» كمسودة' }));
    expect(await screen.findByText('استُعيدت الخطة «نسخة من خطة 1» كمسودة. لا تُستخدم حتى تنشرها.')).toBeInTheDocument();
    expect(db.plans[1]).toMatchObject({ status: 'DRAFT' });
  });

  it('a stale version changes nothing: the action and the save both say so and offer to load again', async () => {
    const { client, db } = setup([mockExitPlan(1, { name_en: 'General' })]);
    const { user } = renderScreen(<ExitPlansPage />, { client, locale: 'en', permissions: MANAGER });
    await screen.findByRole('article', { name: 'General' });
    // Someone else published it meanwhile: the page still holds version 1.
    Object.assign(db.plans[0]!, { ...PUBLISHED, version: 2 });

    await user.click(screen.getByRole('button', { name: 'Edit the plan "General"' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit exit plan' });
    await user.click(within(dialog).getByRole('button', { name: 'Save draft' }));
    expect(await within(dialog).findByText(/Someone else has just changed this plan, so your change was not saved/)).toBeInTheDocument();
    expect(db.plans[0]!.version).toBe(2);
    await user.click(within(dialog).getByRole('button', { name: 'Load again' }));
    const fresh = await screen.findByRole('article', { name: 'General' });
    expect(await within(fresh).findByText('Published')).toBeInTheDocument();

    db.plans[0]!.version = 5;
    await user.click(within(fresh).getByRole('button', { name: 'Archive the plan "General"' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Archive the plan "General"?' })).getByRole('button', { name: 'Archive the plan' }));
    expect(await screen.findByText(/Someone else has just changed this plan, so your change was not saved/)).toBeInTheDocument();
    expect(db.plans[0]!.status).toBe('PUBLISHED');
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    await waitFor(() => expect(screen.queryByText(/Someone else has just changed/)).toBeNull());
  });

  it('previews which plan an employee would get and why, as the server answers it', async () => {
    const world = setup();
    const [, second, third] = world.people.employees;
    world.db.plans = [
      mockExitPlan(1, { ...PUBLISHED, name_ar: 'الخطة العامة', is_default: true, audience: { exclude: [third!.id] } }),
      mockExitPlan(2, { ...PUBLISHED, name_ar: 'خطة بالاسم', audience: { include: [second!.id] } }),
      mockExitPlan(3, { name_ar: 'مسودة', audience: { include: [third!.id] } }),
    ];
    const { user } = renderScreen(<ExitPlansPage />, { client: world.client, permissions: MANAGER });
    const preview = await screen.findByRole('region', { name: 'معاينة: أي خطة يحصل عليها موظف؟' });
    expect(preview).toHaveTextContent('تُحسب على الخطط المنشورة كما هي اليوم. المسودات والخطط المؤرشفة لا تدخل فيها.');
    const pick = await within(preview).findByLabelText(/^الموظف/);
    await waitFor(() => expect(within(pick).getAllByRole('option').length).toBeGreaterThan(1));

    await user.selectOptions(pick, second!.id);
    await user.click(within(preview).getByRole('button', { name: 'اعرض الخطة' }));
    expect(await within(preview).findByText(`لو أُكّدت حالة إنهاء خدمة ${second!.full_name_ar} اليوم لطُبّقت الخطة «خطة بالاسم».`)).toBeInTheDocument();
    expect(within(preview).getByText('السبب: الخطة تسمّيه بالاسم.')).toBeInTheDocument();
    expect(within(preview).getByText(/تنطبق عليه أيضاً خطط منشورة أخرى لم تُختر \(العدد: 1\)/)).toBeInTheDocument();

    // Left out of the default by name, and only a draft names him: no plan, so no tasks.
    await user.selectOptions(pick, third!.id);
    expect(within(preview).queryByText(/خطة بالاسم/)).toBeNull();
    await user.click(within(preview).getByRole('button', { name: 'اعرض الخطة' }));
    expect(await within(preview).findByText(`لا تنطبق على ${third!.full_name_ar} أي خطة منشورة ولا توجد خطة افتراضية: لن تُفتح أي مهام عند تأكيد إنهاء خدمته.`)).toBeInTheDocument();
  });

  it('the preview shows nothing the server keeps back: a published plan on a group the reader may not open', async () => {
    const world = setup();
    world.db.plans = [mockExitPlan(1, { ...PUBLISHED, audience: { group_ids: [GROUP] } })];
    world.db.groupsHidden = true;
    window.history.replaceState(null, '', `/tasks/exit-plans?employee=${world.people.employees[1]!.id}`);
    const { user } = renderScreen(<ExitPlansPage />, { client: world.client, locale: 'en', permissions: MANAGER });
    const preview = await screen.findByRole('region', { name: 'Preview: which plan does an employee get?' });
    // The link from an exit case brings the employee.
    await waitFor(() => expect(within(preview).getByLabelText(/^Employee/)).toHaveValue(world.people.employees[1]!.id));
    await user.click(within(preview).getByRole('button', { name: 'Show the plan' }));
    expect(await within(preview).findByText('The preview cannot be shown: a published plan targets a group whose members you may not see.')).toBeInTheDocument();
    expect(preview).not.toHaveTextContent('Plan 1');
  });

  it('without the right nothing is asked of the server; a refusal by the server reads the same', async () => {
    const hidden = setup();
    const first = renderScreen(<ExitPlansPage />, { client: hidden.client, permissions: grantedPermissions(['tasks.task.read', 'eos.exit.read']) });
    expect(await screen.findByRole('heading', { name: 'لا تملك صلاحية «إدارة المهام التلقائية»، وهي التي تفتح خطط إنهاء الخدمة.' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'خطة جديدة' })).toBeNull();
    expect(hidden.asked.filter((path) => path.startsWith('/v1/exit-plan'))).toEqual([]);
    first.unmount();

    const refused = setup();
    refused.db.mayManage = false;
    renderScreen(<ExitPlansPage />, { client: refused.client, locale: 'en', permissions: MANAGER });
    expect(await screen.findByRole('heading', { name: /You do not have the "Manage automatic tasks" permission/ })).toBeInTheDocument();
    expect(screen.queryByRole('article')).toBeNull();
  });
});

describe('Where the exit plans are reached from, and what an exit shows', () => {
  it('the automatic tasks page opens the exit plans and no longer lists the exit as an event to come', async () => {
    const { client } = setup();
    window.history.replaceState(null, '', '/tasks/rules');
    renderScreen(<RulesPage />, { client, locale: 'en', permissions: MANAGER });
    const entry = await screen.findByRole('region', { name: 'Exit plans' });
    expect(within(entry).getByRole('link', { name: 'Open exit plans' })).toHaveAttribute('href', '/tasks/exit-plans');
    const later = screen.getByRole('region', { name: 'Events that are not available yet' });
    expect(within(later).queryByText(/end of service/i)).toBeNull();
    expect(within(later).getByText('A new employee is hired')).toBeInTheDocument();
  });

  it('on the settlement of a confirmed exit: the plan that ran and the tasks it opened, with the way to the plans', async () => {
    const world = setup();
    const { settlement, exitCase } = confirmExit(world);
    window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
    renderScreen(<EosSettlementPage id={settlement.id} />, { client: world.client, permissions: MANAGER });
    const section = await screen.findByRole('region', { name: 'خطة إنهاء الخدمة ومهامها' });
    expect(await within(section).findByText(/^طُبّقت الخطة «الخطة العامة لإنهاء الخدمة» عند تأكيد الحالة/)).toBeInTheDocument();
    expect(within(section).getByText('هذه المهام كما كانت الخطة يوم التأكيد؛ تعديل الخطة بعد ذلك لا يغيّرها.')).toBeInTheDocument();
    const opened = world.tasks.tasks.filter((task) => task.source === 'OFFBOARDING');
    expect(opened).toHaveLength(2);
    for (const task of opened) expect(within(section).getByRole('link', { name: task.number })).toHaveAttribute('href', `/tasks/${task.id}`);
    expect(within(section).getByRole('link', { name: 'إدارة خطط إنهاء الخدمة' })).toHaveAttribute('href', '/tasks/exit-plans');
    expect(world.asked).toContain('/v1/task-rule-runs');
    expect(exitCase.settlement_id).toBe(settlement.id);
  });

  it('a reader of exits who does not manage the plans sees that a plan exists for the case, not which one', async () => {
    const world = setup();
    const { settlement } = confirmExit(world);
    renderScreen(<EosSettlementPage id={settlement.id} />, {
      client: world.client,
      locale: 'en',
      permissions: grantedPermissions(['eos.settlement.read', 'eos.exit.read']),
    });
    const section = await screen.findByRole('region', { name: 'Exit plan and its tasks' });
    expect(await within(section).findByText('Seeing the plan that ran for this case and its tasks needs the "Manage automatic tasks" permission.')).toBeInTheDocument();
    expect(section).not.toHaveTextContent('General exit plan');
    expect(within(section).queryByRole('link')).toBeNull();
    expect(world.asked).not.toContain('/v1/task-rule-runs');
  });

  it('without eos.exit.read the settlement says nothing about an exit case or a plan, and asks nothing', async () => {
    const world = setup();
    const { settlement } = confirmExit(world);
    renderScreen(<EosSettlementPage id={settlement.id} />, {
      client: world.client,
      locale: 'en',
      permissions: grantedPermissions(['eos.settlement.read', 'tasks.rule.manage']),
    });
    await screen.findByRole('heading', { name: 'Final settlement and end-of-service dues' });
    expect(screen.queryByRole('region', { name: 'Exit plan and its tasks' })).toBeNull();
    expect(document.body).not.toHaveTextContent('General exit plan');
    expect(world.asked).not.toContain('/v1/eos/exit-cases');
    expect(world.asked).not.toContain('/v1/task-rule-runs');
  });

  it('a settlement that no exit case made shows no plan section', async () => {
    const world = setup();
    const settlement = addMockSettlement(world.eos, { employee_id: world.people.employees[2]!.id, termination_type: 'RESIGNATION', last_working_day: world.people.today });
    renderScreen(<EosSettlementPage id={settlement.id} />, { client: world.client, locale: 'en', permissions: MANAGER });
    await screen.findByRole('heading', { name: 'Final settlement and end-of-service dues' });
    await waitFor(() => expect(world.asked).toContain('/v1/eos/exit-cases'));
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Exit plan and its tasks' })).toBeNull());
  });

  it('an assignee without eos.exit.read reads "an exit plan" on his task, never the name of the plan', async () => {
    const world = setup([mockExitPlan(1, { ...PUBLISHED, is_default: true, name_ar: 'خطة المفصولين تأديبياً', name_en: 'Disciplinary dismissal plan', lines: [mockPlanLine('استلام العهد', { assignee: { kind: 'SUBJECT', membership_id: null, role_id: null } })] })]);
    confirmExit(world);
    const task = world.tasks.tasks.find((item) => item.source === 'OFFBOARDING')!;
    window.history.replaceState(null, '', `/tasks/${task.id}`);
    const assignee = renderScreen(<TaskRoutePage />, { client: world.client, permissions: grantedPermissions(['tasks.task.create']) });
    expect(await screen.findByText('النظام · خطة إنهاء خدمة')).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent('خطة المفصولين تأديبياً');
    assignee.unmount();

    renderScreen(<TaskRoutePage />, { client: world.client, permissions: grantedPermissions(['tasks.task.create', 'eos.exit.read']) });
    expect(await screen.findByText('النظام · خطة إنهاء الخدمة «خطة المفصولين تأديبياً»')).toBeInTheDocument();
  });

  it('the role of a plan line is kept as chosen (a task for a role pool)', async () => {
    const { client, sent } = setup([]);
    const { user } = renderScreen(<ExitPlansPage />, { client, locale: 'en', permissions: MANAGER });
    await user.click(await screen.findByRole('button', { name: 'New plan' }));
    const dialog = await screen.findByRole('dialog', { name: 'New exit plan' });
    await user.type(within(dialog).getByLabelText(/^Task title/), 'Close the accounts');
    await user.selectOptions(await within(dialog).findByLabelText(/^Role/), FINANCE_ROLE_ID);
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'خطة');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Plan');
    await user.click(within(dialog).getByRole('button', { name: 'Save draft' }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]!.body).toMatchObject({ audience: { include: [], exclude: [] }, lines: [{ assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID } }] });
  });
});
