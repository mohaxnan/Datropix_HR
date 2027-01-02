import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MOCK_COLLEAGUE, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import type { DryRunStep, StepSpec } from '../approvalsTypes';
import { fallbackKey } from './dryRunUi';
import { RequestTypeDesigner } from './RequestTypeDesigner';

// The options of a step as the server takes them (T-0236): who may decide, and what lateness may do.
configure({ asyncUtilTimeout: 8_000 });
vi.setConfig({ testTimeout: 30_000 });

const LONG = 'إجازة طويلة';
const GENERAL = 'المسار العام';
const HR: StepSpec = { actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' };

function setup({ code, steps, typeName, extra = [] }: { code?: string; steps?: StepSpec[]; typeName?: string; extra?: RequestHandler[] } = {}) {
  const db = createApprovalsDb({ withRequests: false });
  const type = typeName ? db.types.find((one) => one.name_en === typeName)! : db.types[0]!;
  if (code) type.code = code;
  const chains = db.chains.filter((chain) => chain.request_type_id === type.id);
  if (steps) chains[0]!.steps = steps;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(createPeopleDb({ count: 6 })), ...createApprovalsHandlers(db)]);
  window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=paths`);
  const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
  const edit = async (name = chains[0]!.name) => {
    await user.click(await screen.findByRole('button', { name: `Edit ${name}` }));
    return within(await screen.findByRole('dialog'));
  };
  return { db, type, chain: chains[0]!, user, edit };
}

const values = (select: HTMLElement) => within(select).getAllByRole('option').map((option) => (option as HTMLOptionElement).value);
const closed = () => waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('a stored path whose last step is skipped when late', () => {
  it('says so and why in the list and the editor, and keeps everything else when it is saved', async () => {
    const { chain, user, edit } = setup();
    const before = structuredClone(chain);
    const row = within((await screen.findByRole('rowheader', { name: LONG })).closest('tr')!);
    expect(row.getByText(/^Set to “Skip automatically”, which no longer applies: lateness never approves a request/)).toBeInTheDocument();

    const dialog = await edit();
    const last = within(dialog.getByRole('group', { name: 'Step 2' }));
    expect(last.getByLabelText('If overdue')).toHaveValue('ESCALATE');
    expect(values(last.getByLabelText('If overdue'))).toEqual(['ESCALATE', 'DELEGATE', 'REASSIGN']);
    expect(last.getByText(/^This step was set to “Skip automatically” when overdue, which no longer applies/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();

    expect(chain.steps).toEqual([expect.objectContaining(before.steps[0]!), expect.objectContaining({ ...before.steps[1]!, on_timeout: 'ESCALATE' })]);
    expect(chain).toMatchObject({ name: before.name, priority: before.priority, condition: before.condition, active: before.active });
    expect(screen.queryByText(/which no longer applies/)).not.toBeInTheDocument();
  });

  it('can still be moved in the order', async () => {
    const { chain, user } = setup();
    await user.click(await screen.findByRole('button', { name: `Move ${GENERAL} earlier` }));
    expect(await screen.findByText(`“${GENERAL}” is now in place 1.`)).toBeInTheDocument();
    expect(chain.steps[1]).toMatchObject({ role_code: 'hr_admin', sla_days: 3, on_timeout: 'ESCALATE' });
  });
});

describe('what a step offers when it is late', () => {
  it('a skip on an earlier step, not on the last one of a person, also before an automatic step', async () => {
    const { user, edit } = setup({ steps: [HR, HR] });
    const dialog = await edit();
    const step = (n: number) => within(dialog.getByRole('group', { name: `Step ${n}` }));
    const late = (n: number) => values(step(n).getByLabelText('If overdue'));
    expect(late(1)).toContain('AUTO_SKIP');
    expect(late(2)).not.toContain('AUTO_SKIP');
    expect(step(2).getByText(/never approved or skipped because it is late/)).toBeInTheDocument();
    await user.selectOptions(step(2).getByLabelText(/^Approver/), 'AUTO_APPROVE');
    expect(late(1)).not.toContain('AUTO_SKIP');
  });

  it('a form that asks for an amount: said on the tab, and no step is skipped', async () => {
    const { user, edit } = setup({ typeName: 'Expense claim', steps: [HR, HR] });
    expect(await screen.findByText(/^The form of this request asks for an amount/)).toBeInTheDocument();
    const dialog = await edit();
    const first = within(dialog.getByRole('group', { name: 'Step 1' }));
    expect(values(first.getByLabelText('If overdue'))).toEqual(['ESCALATE', 'DELEGATE', 'REASSIGN']);
    expect(values(first.getByLabelText(/^Approver/))).toContain('AUTO_APPROVE');
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
  });

  it('a resignation is neither approved nor rejected by the system', async () => {
    const { edit } = setup({ code: 'resignation', steps: [HR] });
    const dialog = await edit();
    const offered = values(dialog.getByLabelText(/^Approver/));
    expect(offered).not.toContain('AUTO_APPROVE');
    expect(offered).not.toContain('AUTO_REJECT');
    expect(screen.getAllByText(/^A person always decides this request/).length).toBeGreaterThan(0);
  });

  it.each([
    ['NOT_ON_LAST_STEP', /^The last step a person decides cannot be approved or skipped/],
    ['NOT_ALLOWED_FOR_MONEY', /^No step of this request can be approved or skipped/],
  ])('puts the refusal %s of the server at the field', async (code, words) => {
    const refuse = http.put('*/v1/approvals/chains/:id', () =>
      HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'steps[1].on_timeout', code }] } }, { status: 400 }),
    );
    const { user, edit } = setup({ steps: [HR, HR], extra: [refuse] });
    const dialog = await edit();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    const step = within(dialog.getByRole('group', { name: 'Step 2' }));
    expect(await step.findByText(words)).toBeInTheDocument();
    expect(step.getByLabelText('If overdue')).toHaveAttribute('aria-invalid', 'true');
  });
});

describe('who decides a step', () => {
  it.each([
    ['AREA_MANAGER', 'Area manager', /as set on the areas page/, 'area_manager'],
    ['BUSINESS_UNIT_MANAGER', 'Business unit manager', /as set on the business units page/, 'business_unit_manager'],
    ['GROUP_MANAGER', 'Employee group manager', /the oldest group whose manager can approve counts/, 'group_manager'],
  ] as const)('%s: explained, saved and named', async (actor, name, hint, key) => {
    const { chain, user, edit } = setup({ steps: [HR] });
    const dialog = await edit();
    await user.selectOptions(dialog.getByLabelText(/^Approver/), actor);
    expect(dialog.getByText(hint)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();
    expect(chain.steps).toEqual([expect.objectContaining({ actor, sla_days: 2 })]);
    expect(screen.getByText(name)).toBeInTheDocument();
    const step = (fallback_reason: string) => ({ actor, fallback_reason }) as DryRunStep;
    expect(fallbackKey(step('no_actor'))).toBe(`no_${key}`);
    expect(fallbackKey(step('skipped'))).toBe(`skipped_${key}`);
  });

  it('a named person who has left: said in the list and refused at the field until another is chosen', async () => {
    const { db, chain, user, edit } = setup({ steps: [{ actor: 'PERSON', membership_id: MOCK_COLLEAGUE, sla_days: 2, on_timeout: 'ESCALATE' }] });
    db.members.find((member) => member.membership_id === MOCK_COLLEAGUE)!.status = 'SUSPENDED';
    const LEFT = /^Khalid Ali.* is not an active user of the company\. Choose someone else\.$/;
    expect(await screen.findByText(LEFT)).toBeInTheDocument();
    const version = chain.version;
    const dialog = await edit();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('The chosen person is not an active user of the company. Choose someone else.')).toBeInTheDocument();
    expect(chain.version).toBe(version);
  });
});
