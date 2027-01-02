import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createDisciplineDb, createDisciplineHandlers } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { countCategories, matchesRule } from './ruleModel';
import { ViolationTypesPage } from './ViolationTypesPage';

vi.setConfig({ testTimeout: 25_000 });

const HR_ADMIN = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord, PERMISSION.disciplineRuleManage]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead]);

function setup(permissions = HR_ADMIN) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people });
  const saved: Array<Record<string, unknown>> = [];
  const watch = http.put('*/v1/discipline/violation-types/:code*', async ({ request }) => {
    saved.push((await request.clone().json()) as Record<string, unknown>);
    return undefined;
  });
  const client = createMockApiClient([watch, ...createPeopleHandlers(people), ...createApprovalsHandlers(createApprovalsDb({ withRequests: false })), ...createDisciplineHandlers(db)]);
  return { db, saved, ...renderScreen(<ViolationTypesPage />, { client, permissions, locale: 'en' }) };
}

const rule = async (name: RegExp) => within(await screen.findByRole('table')).getByRole('rowheader', { name }).closest('tr')!;
type User = ReturnType<typeof setup>['user'];
async function edit(user: User, name: RegExp) {
  await user.click(within(await rule(name)).getByRole('button', { name: /^Edit/ }));
  return screen.findByRole('dialog', { name: 'Edit violation' });
}

describe('the list of the rules', () => {
  it('counts what is on in each category, and finds a rule by its words or number', async () => {
    const { db, user } = setup();
    db.types[1]!.active = false;
    await user.click(await screen.findByRole('button', { name: 'Working hours (1 of 2 on)' }));
    expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(1 + 2);
    await user.click(screen.getByRole('button', { name: /^All \(3 of 4 on\)/ }));
    await user.type(screen.getByRole('searchbox'), 'smoking');
    expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(1 + 1);
    await user.clear(screen.getByRole('searchbox'));
    await user.type(screen.getByRole('searchbox'), 'nothing like it');
    expect(screen.getByText('No violation matches this search')).toBeInTheDocument();
    expect(matchesRule(db.types[3]!, '٤')).toBe(true);
    expect(countCategories(db.types).map((one) => one.total)).toEqual([2, 1, 1]);
  });

  it('switches a rule without taking it for checked, and only for who manages the rules', async () => {
    const { db, saved, user, unmount } = setup();
    await user.click(within(await rule(/Smoking/)).getByRole('switch'));
    expect(await screen.findByText(/“Smoking in a banned area” was switched off/)).toBeInTheDocument();
    expect(db.types[2]).toMatchObject({ active: false, needs_verification: true });
    // Nothing but the switch goes: what somebody else changed meanwhile stays (q1184-5).
    expect(saved).toEqual([{ active: false }]);
    unmount();
    setup(READER);
    expect(within(await rule(/Smoking/)).queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('button', { name: /Edit|Add a violation/ })).toBeNull();
  });
});

describe('the steps of a rule', () => {
  it('follows the law or the company, step by step, and goes back to the law', async () => {
    const { db, user } = setup();
    let dialog = await edit(user, /Smoking/);
    const second = within(dialog).getByRole('group', { name: '2nd time' });
    expect(within(second).getByRole('radio', { name: "As the regulation: Deduction of 25% of a day's wage" })).toBeChecked();
    expect(within(second).queryByRole('textbox')).toBeNull();
    await user.click(within(second).getByRole('radio', { name: "The company's own penalty" }));
    const percent = within(second).getByRole('textbox');
    await user.clear(percent);
    await user.type(percent, '600');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText(/between 0.01 and 500/)).toBeInTheDocument();
    await user.clear(percent);
    await user.type(percent, '50');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types[2]!.step_sources).toEqual(['LAW', 'OWN', 'LAW', 'LAW']));
    expect(db.types[2]!.penalties[1]!.deduction_bp).toBe(5_000);
    expect(db.types[2]!.needs_verification).toBe(false);
    expect(await within(await rule(/Smoking/)).findByText("The company's own penalty")).toBeInTheDocument();

    dialog = await edit(user, /Smoking/);
    await user.click(within(dialog).getByRole('button', { name: 'Back to the penalties of the regulation' }));
    const ask = await screen.findByRole('dialog', { name: 'Back to the penalties of the regulation' });
    expect(within(ask).getByText(/2nd time: Deduction of 25%/)).toBeInTheDocument();
    await user.click(within(ask).getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(db.types[2]!.step_sources).toEqual(['LAW', 'LAW', 'LAW', 'LAW']));
  });

  it('holds 1 to 10 steps', async () => {
    const { db, user } = setup();
    const dialog = await edit(user, /Smoking/);
    const steps = () => within(dialog).getAllByRole('group', { name: /time$/ });
    for (let n = 5; n <= 10; n += 1) await user.click(within(dialog).getByRole('button', { name: 'Add a step' }));
    expect(steps()).toHaveLength(10);
    expect(within(dialog).queryByRole('button', { name: 'Add a step' })).toBeNull();
    expect(within(dialog).getByText('Up to 10 steps.')).toBeInTheDocument();
    // The law has nothing to follow after its fourth.
    expect(within(steps()[4]!).queryByRole('radio')).toBeNull();
    for (let n = 10; n > 1; n -= 1) await user.click(within(dialog).getByRole('button', { name: 'Remove the last step' }));
    expect(steps()).toHaveLength(1);
    expect(within(dialog).queryByRole('button', { name: 'Remove the last step' })).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types[2]!.penalties).toHaveLength(1));
  });

  it('goes to the rule before and after, never over something unsaved', async () => {
    const { user } = setup();
    let dialog = await edit(user, /Late up to/);
    expect(within(dialog).getByRole('button', { name: 'Previous' })).toBeDisabled();
    await user.click(within(dialog).getByRole('button', { name: 'Next' }));
    dialog = await screen.findByRole('dialog', { name: 'Edit violation' });
    await waitFor(() => expect(within(dialog).getByLabelText(/^Name in English/)).toHaveValue('Absence of one day without excuse'));
    await user.type(within(dialog).getByLabelText(/^Name in English/), '!');
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled();
    expect(within(dialog).getByText('Save the change before you move on.')).toBeInTheDocument();
  });

  it('says whom it applies to: everyone is sent as the empty choice', async () => {
    const { db, saved, user } = setup();
    db.types[0]!.applies_to = { exclude: [db.people.employees[2]!.id] };
    const dialog = await edit(user, /Late up to/);
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.click(within(dialog).getByLabelText('Not recorded without an attachment'));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toMatchObject({ applies_to: {}, attachments_required: true });
  });
});

describe('rules of the company', () => {
  async function add(user: User, db: ReturnType<typeof setup>['db']) {
    await user.click(await screen.findByRole('button', { name: 'Add a violation' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a violation to the table' });
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'استخدام الجوال أثناء العمل');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Phone use at work');
    // The code comes from the English name; a category can be added on the way.
    expect(within(dialog).getByLabelText(/^Code/)).toHaveValue('phone_use_at_work');
    await user.click(within(dialog).getByRole('button', { name: 'Add a category' }));
    const category = await screen.findByRole('dialog', { name: 'New category' });
    await user.type(within(category).getByLabelText(/^Name in Arabic/), 'الأجهزة');
    await user.click(within(category).getByRole('button', { name: 'Save' }));
    expect(within(category).getByLabelText(/^Name in English/)).toBeInvalid();
    await user.type(within(category).getByLabelText(/^Name in English/), 'Devices');
    await user.click(within(category).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(within(dialog).getByLabelText(/^Category/)).toHaveDisplayValue('Devices'));
    await user.click(within(dialog).getByRole('button', { name: 'Add a step' }));
    await user.selectOptions(within(dialog).getByLabelText('Penalty (time 2)'), 'DEDUCTION');
    await user.type(within(dialog).getByLabelText(/Deduction.*\(time 2\)|time 2\).*/, { selector: 'input' }), '10');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types).toHaveLength(5));
  }

  it('are added with their own steps and deleted again', async () => {
    const { db, user } = setup();
    await add(user, db);
    expect(db.types[4]).toMatchObject({ code: 'phone_use_at_work', category: db.categories[3]!.code, active: true, source: 'OWN' });
    expect(db.types[4]!.penalties.map((p) => p.kind)).toEqual(['WRITTEN_WARNING', 'DEDUCTION']);
    const dialog = await edit(user, /Phone use/);
    expect(within(dialog).queryByRole('button', { name: /Back to the penalties/ })).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Delete the violation' }));
    const ask = await screen.findByRole('dialog', { name: 'Delete “Phone use at work”' });
    expect(within(ask).getByText(/Approval conditions that use this violation no longer apply/)).toBeInTheDocument();
    await user.click(within(ask).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(db.types).toHaveLength(4));
    expect(await screen.findByText('“Phone use at work” was deleted.')).toBeInTheDocument();
  });

  it('one that a violation names is switched off instead; a rule of the law has no delete', async () => {
    const { db, user } = setup();
    await add(user, db);
    db.violations[0]!.violation_code = 'phone_use_at_work';
    let dialog = await edit(user, /Phone use/);
    await user.click(within(dialog).getByRole('button', { name: 'Delete the violation' }));
    const ask = await screen.findByRole('dialog', { name: 'Delete “Phone use at work”' });
    await user.click(within(ask).getByRole('button', { name: 'Delete' }));
    expect(await within(ask).findByText(/It can't be deleted/)).toBeInTheDocument();
    await user.click(within(ask).getByRole('button', { name: 'Switch it off' }));
    await waitFor(() => expect(db.types[4]!.active).toBe(false));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    dialog = await edit(user, /Late up to/);
    expect(within(dialog).queryByRole('button', { name: 'Delete the violation' })).toBeNull();
  });
});

describe('the categories of the company', () => {
  it('are named again, and deleted only when no rule is in them', async () => {
    const { db, user } = setup();
    db.categories.push({ code: 'SAFETY', name_ar: 'السلامة', name_en: 'Safety' });
    await rule(/Smoking/);
    await user.click(screen.getByRole('button', { name: 'Violation categories' }));
    const list = await screen.findByRole('dialog', { name: 'Violation categories' });
    const renameIt = await within(list).findByRole('button', { name: 'Rename Conduct' });
    expect(within(list).queryByRole('button', { name: 'Delete Conduct' })).toBeNull();
    await user.click(renameIt);
    const rename = await screen.findByRole('dialog', { name: 'Rename the category' });
    const name = within(rename).getByLabelText(/^Name in English/);
    await user.clear(name);
    await user.type(name, 'Behaviour');
    await user.click(within(rename).getByRole('button', { name: 'Save' }));
    const again = await screen.findByRole('dialog', { name: 'Violation categories' });
    expect(within(again).getByText('Behaviour')).toBeInTheDocument();
    await user.click(within(again).getByRole('button', { name: 'Delete Safety' }));
    const ask = await screen.findByRole('dialog', { name: 'Delete the category “Safety”' });
    // Somebody puts a rule into it meanwhile.
    db.types[3]!.category = 'SAFETY';
    await user.click(within(ask).getByRole('button', { name: 'Delete' }));
    expect(await within(ask).findByText(/A violation was added to this category/)).toBeInTheDocument();
    expect(within(ask).queryByRole('button', { name: 'Delete' })).toBeNull();
    db.types[3]!.category = 'BEHAVIOUR';
    await user.click(within(ask).getByRole('button', { name: 'Cancel' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Violation categories' })).getByRole('button', { name: 'Delete Safety' }));
    await user.click(within(await screen.findByRole('dialog', { name: /Safety/ })).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(db.categories.map(({ code }) => code)).toEqual(['WORK_HOURS', 'WORK_ORGANISATION', 'BEHAVIOUR']));
    await user.click(within(await screen.findByRole('dialog', { name: 'Violation categories' })).getAllByRole('button', { name: 'Close' })[0]!);
    expect(screen.getByRole('button', { name: 'Behaviour (1 of 1 on)' })).toBeInTheDocument();
  });

  it('one without a name is known by its code until it is named', async () => {
    const { db, user } = setup();
    db.types[3]!.category = 'OLD_ONE';
    expect(await screen.findByRole('button', { name: 'OLD_ONE (1 of 1 on)' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Violation categories' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Violation categories' })).getByRole('button', { name: 'Rename OLD_ONE' }));
    const dialog = await screen.findByRole('dialog', { name: 'Rename the category' });
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'قديم');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Old one');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.categories[3]).toEqual({ code: 'OLD_ONE', name_ar: 'قديم', name_en: 'Old one' }));
  });

  it('a stated severity can be taken away again', async () => {
    const { db, saved, user } = setup();
    db.types[2]!.severity = 'HIGH';
    const dialog = await edit(user, /Smoking/);
    await user.selectOptions(within(dialog).getByLabelText(/^Severity/), 'Not stated');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types[2]!.severity).toBeNull());
    expect(saved[0]).toMatchObject({ severity: null });
  });
});
