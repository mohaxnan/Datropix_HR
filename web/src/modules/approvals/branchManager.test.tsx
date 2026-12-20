import { configure, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import type { DryRunStep, StepSpec } from './approvalsTypes';
import { fallbackKey } from './designer/dryRunUi';
import { RequestTypeDesigner } from './designer/RequestTypeDesigner';

configure({ asyncUtilTimeout: 8_000 });

const HR: StepSpec = { actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' };
const BRANCH: StepSpec = { actor: 'BRANCH_MANAGER', sla_days: 2, on_timeout: 'ESCALATE' };
const MAIN: StepSpec = { actor: 'MAIN_DEPARTMENT_HEAD', sla_days: 2, on_timeout: 'ESCALATE' };

/** The general HR request with `steps` on every path; nobody heads a branch or a main department unless set. */
function mockApi(steps?: StepSpec[]) {
  const people = createPeopleDb({ count: 6 });
  const db = createApprovalsDb({ withRequests: false });
  const type = db.types.find((candidate) => candidate.name_en === 'General HR request')!;
  if (steps) for (const chain of db.chains) if (chain.request_type_id === type.id) chain.steps = steps;
  const puts: URL[] = [];
  const spy = http.put('*/v1/approvals/chains/:id', ({ request }) => {
    puts.push(new URL(request.url));
    return undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(people), ...createApprovalsHandlers(db)]);
  return { client, db, type, puts };
}

const open = (id: string, tab: string) => window.history.replaceState(null, '', `/admin/request-types/${id}?tab=${tab}`);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('main department head and branch manager steps (T-0236 slice 3)', () => {
  it('names whom each looked for when nobody was found (server reason no_actor)', () => {
    const step = (actor: DryRunStep['actor'], fallback_reason: string): DryRunStep =>
      ({ actor, role_code: null, manager_level: null, assignee_membership_id: null, assignee_role_code: 'hr_admin', assignee: null, fallback_reason }) as DryRunStep;
    expect(fallbackKey(step('BRANCH_MANAGER', 'no_actor'))).toBe('no_branch_manager');
    expect(fallbackKey(step('BRANCH_MANAGER', 'skipped'))).toBe('skipped_branch_manager');
    expect(fallbackKey(step('MAIN_DEPARTMENT_HEAD', 'no_actor'))).toBe('no_main_department_head');
    expect(fallbackKey(step('MAIN_DEPARTMENT_HEAD', 'skipped'))).toBe('skipped_main_department_head');
    // A reason the step kind has no own sentence for keeps the general one.
    expect(fallbackKey(step('BRANCH_MANAGER', 'self_actor'))).toBe('self_actor');
  });

  it('offers both kinds in the path dialog, explains them and follows the step’s "if nobody" choice', async () => {
    const { client, db, type } = mockApi([HR]);
    open(type.id, 'paths');
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add approval path' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Path name/), 'Branch path');
    const first = within(dialog.getByRole('group', { name: 'Step 1' }));
    const actor = first.getByLabelText(/^Approver/);
    const offered = within(actor).getAllByRole('option').map((option) => option.getAttribute('value'));
    expect(offered).toEqual(expect.arrayContaining(['MAIN_DEPARTMENT_HEAD', 'BRANCH_MANAGER']));
    expect(within(actor).getByRole('option', { name: 'Branch manager' })).toBeInTheDocument();
    expect(within(actor).getByRole('option', { name: 'Main department head' })).toBeInTheDocument();

    await user.selectOptions(actor, 'BRANCH_MANAGER');
    expect(first.getByText(/The manager of the employee's work location/)).toBeInTheDocument();
    // The only step is the last one: nobody → HR admin, said in its own words.
    expect(first.getByText("If no manager of the employee's work location can approve, the step goes to the HR admin.")).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: 'Add step' }));
    await user.selectOptions(first.getByLabelText(/^If no approver is found/), 'SKIP');
    expect(first.getByText(/a location without a manager/)).toBeInTheDocument();
    const second = within(dialog.getByRole('group', { name: 'Step 2' }));
    await user.selectOptions(second.getByLabelText(/^Approver/), 'MAIN_DEPARTMENT_HEAD');
    expect(second.getByText('If no main department head can approve, the step goes to the HR admin.')).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const saved = db.chains.find((chain) => chain.name === 'Branch path')!;
    expect(saved.steps[0]).toMatchObject({ actor: 'BRANCH_MANAGER', if_no_actor: 'SKIP' });
    expect(saved.steps[1]).toMatchObject({ actor: 'MAIN_DEPARTMENT_HEAD' });
    expect(saved.steps[1]).not.toHaveProperty('if_no_actor');
    expect(screen.getAllByText('Branch manager').length).toBeGreaterThan(0);
  });

  it.each([
    ['handed on', [BRANCH, HR], "No manager of the employee's work location can approve; the step goes to the HR admin."],
    ['skipped', [{ ...BRANCH, if_no_actor: 'SKIP' } as StepSpec, HR], "No manager of the employee's work location can approve; the step will be skipped."],
    ['handed on', [MAIN, HR], 'No main department head can approve; the step goes to the HR admin.'],
  ])('the test tab says the step is %s when nobody holds the post', async (_, steps, sentence) => {
    const { client, type } = mockApi(steps);
    open(type.id, 'test');
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Try it' }));
    expect(await screen.findByText(sentence)).toBeInTheDocument();
  });
});

describe('path order names the version it read (q569-1)', () => {
  it('sends expected_version on every move', async () => {
    const { client, db, puts } = mockApi();
    open(db.types[0]!.id, 'paths');
    const { user } = renderScreen(<RequestTypeDesigner id={db.types[0]!.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Move المسار العام earlier' }));
    expect(await screen.findByText('“المسار العام” is now in place 1.')).toBeInTheDocument();
    // Two published paths swap through a free number: one path is saved twice, the second time with its new version.
    expect(puts.map((url) => url.searchParams.get('expected_version'))).toEqual(['1', '1', '2']);
  });

  it('says someone else changed the paths, saves nothing over them and reloads on request', async () => {
    const { client, db } = mockApi();
    open(db.types[0]!.id, 'paths');
    const { user } = renderScreen(<RequestTypeDesigner id={db.types[0]!.id} />, { client, locale: 'en' });
    await screen.findByRole('button', { name: 'Move المسار العام earlier' });
    // Another admin saved both paths after this screen read them.
    const before = db.chains.map((chain) => ({ id: chain.id, priority: chain.priority }));
    for (const chain of db.chains) chain.version += 1;
    await user.click(screen.getByRole('button', { name: 'Move المسار العام earlier' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Someone else changed these paths after you opened them');
    expect(db.chains.map((chain) => ({ id: chain.id, priority: chain.priority }))).toEqual(before);

    await user.click(screen.getByRole('button', { name: 'Reload the paths' }));
    await waitFor(() => expect(screen.queryByText(/Someone else changed these paths/)).not.toBeInTheDocument());
    await user.click(await screen.findByRole('button', { name: 'Move المسار العام earlier' }));
    expect(await screen.findByText('“المسار العام” is now in place 1.')).toBeInTheDocument();
  });

  it('the edit dialog sends the version it opened with and offers a reload when the path changed (q573-1)', async () => {
    const { client, db, puts } = mockApi();
    open(db.types[0]!.id, 'paths');
    const { user } = renderScreen(<RequestTypeDesigner id={db.types[0]!.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit المسار العام' }));
    let dialog = within(await screen.findByRole('dialog'));
    // Another admin saved the same path while this dialog was open.
    const chain = db.chains.find((candidate) => candidate.name === 'المسار العام')!;
    const opened = chain.version;
    chain.version += 1;
    const stepsBefore = JSON.stringify(chain.steps);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('Someone else changed this path after you opened it');
    expect(puts.at(-1)!.searchParams.get('expected_version')).toBe(String(opened));
    expect(JSON.stringify(chain.steps)).toBe(stepsBefore);

    await user.click(dialog.getByRole('button', { name: 'Reload the paths' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await user.click(await screen.findByRole('button', { name: 'Edit المسار العام' }));
    dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(puts.at(-1)!.searchParams.get('expected_version')).toBe(String(opened + 1));
  });
});
