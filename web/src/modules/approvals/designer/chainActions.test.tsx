import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { type ApprovalsDb, MOCK_COLLEAGUE, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { emptyForms } from '@/mocks/requestDesignerMock';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import type { AfterAction, ChainInput } from '../approvalsTypes';
import { RequestTypeDesigner } from './RequestTypeDesigner';

// Copy and removal of a path, and what it does after the approval (T-0236).
configure({ asyncUtilTimeout: 8_000 });
vi.setConfig({ testTimeout: 30_000 });

const LONG = 'إجازة طويلة';
const GENERAL = 'المسار العام';
const NOTICE: AfterAction = { kind: 'NOTICE', to: { requester: true, membership_ids: [MOCK_COLLEAGUE] }, text_ar: null, text_en: 'Hand over your work.' };

function setup({ actions, extra = [], prepare, tab = 'paths' }: { tab?: string; actions?: AfterAction[]; extra?: RequestHandler[]; prepare?: (db: ApprovalsDb) => unknown } = {}) {
  const db = createApprovalsDb({ withRequests: false });
  prepare?.(db);
  const type = db.types[0]!;
  const chain = (name: string) => db.chains.find((one) => one.name === name)!;
  if (actions) chain(GENERAL).after_actions = actions;
  const sent: ChainInput[] = [];
  const spy = http.put('*/v1/approvals/chains/:id', async ({ request }) => {
    sent.push((await request.clone().json()) as ChainInput);
    return undefined;
  });
  const client = createMockApiClient([...extra, spy, ...createPeopleHandlers(createPeopleDb({ count: 6 })), ...createApprovalsHandlers(db)]);
  window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=${tab}`);
  const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
  const edit = async (name = GENERAL) => {
    await user.click(await screen.findByRole('button', { name: `Edit ${name}` }));
    return within(await screen.findByRole('dialog'));
  };
  const menu = async (name: string, action: 'Copy' | 'Delete') => {
    await user.click(await screen.findByRole('button', { name: `More options for ${name}` }));
    await user.click(await screen.findByRole('menuitem', { name: action }));
    return within(await screen.findByRole('dialog'));
  };
  const row = (name: string) => within(screen.getByRole('button', { name: `Edit ${name}`, hidden: true }).closest('tr')!);
  return { db, chain, sent, user, edit, menu, row };
}
const closed = () => waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
const refuseDelete = (field: string, code: string) =>
  http.delete('*/v1/approvals/chains/:id', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field, code }] } }, { status: 409 }));

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('copy of a path', () => {
  it('adds a draft under its own name; published, it takes the next free place', async () => {
    const { chain, user, edit, menu, row } = setup({ actions: [NOTICE] });
    const dialog = await menu(GENERAL, 'Copy');
    expect(dialog.getByText(/used for no request until you publish it/)).toBeInTheDocument();
    const name = dialog.getByLabelText(/^Path name/);
    expect(name).toHaveValue(`Copy of ${GENERAL}`);
    await user.clear(name);
    await user.click(dialog.getByRole('button', { name: 'Copy' }));
    expect(await dialog.findByText('This field is required.')).toBeInTheDocument();
    await user.type(name, 'Second path');
    await user.click(dialog.getByRole('button', { name: 'Copy' }));
    await closed();
    expect(screen.getByText('“Second path” was added as a draft. Edit it, then publish it.')).toBeInTheDocument();
    expect(row('Second path').getByText('Draft')).toBeInTheDocument();
    expect(chain('Second path')).toMatchObject({ active: false, steps: chain(GENERAL).steps, after_actions: [NOTICE], priority: 100 });

    const editor = await edit('Second path');
    await user.click(editor.getByRole('radio', { name: /^Published/ }));
    await user.click(editor.getByRole('button', { name: 'Save' }));
    await closed();
    expect(chain('Second path')).toMatchObject({ active: true, priority: 99 });
  });

  it('says before the save that a copy of the general path in the last place takes its requests', async () => {
    const { user, edit, menu } = setup({ prepare: (db) => (db.chains.find((one) => one.name === GENERAL)!.priority = 0) });
    const dialog = await menu(GENERAL, 'Copy');
    await user.click(dialog.getByRole('button', { name: 'Copy' }));
    await closed();
    const editor = await edit(`Copy of ${GENERAL}`);
    expect(editor.queryByText(/This path has no condition and comes before/)).toBeNull();
    await user.click(editor.getByRole('radio', { name: /^Published/ }));
    expect(editor.getByText(new RegExp(`This path has no condition and comes before: ${GENERAL}\\.`))).toBeInTheDocument();
  });

  it('says what to do when a stored step is not allowed any more', async () => {
    const { db, user, menu } = setup();
    const before = db.chains.length;
    const dialog = await menu(LONG, 'Copy');
    await user.click(dialog.getByRole('button', { name: 'Copy' }));
    expect(await dialog.findByText(/a condition, a step or an action that is no longer allowed/)).toBeInTheDocument();
    expect(db.chains).toHaveLength(before);
  });
});

describe('removal of a path', () => {
  it('asks first, says what happens to waiting requests, then takes it off the list', async () => {
    const { db, user, menu } = setup();
    const dialog = await menu(LONG, 'Delete');
    expect(dialog.getByText(/Requests waiting on it finish their steps/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText(`The path “${LONG}” was deleted.`)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: `Edit ${LONG}` })).not.toBeInTheDocument();
    expect(db.chains.map((one) => one.name)).not.toContain(LONG);
  });

  it('keeps the only published path without a condition', async () => {
    const { menu } = setup();
    const dialog = await menu(GENERAL, 'Delete');
    expect(dialog.getByText(/^This path can't be deleted: it is the only published path/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
  });

  it.each([
    ['LAST_FALLBACK', 'chain', /^This path can't be deleted/],
    ['STALE_VERSION', 'expected_version', /^Someone else changed this path/],
  ])('the server refuses with %s', async (code, field, words) => {
    const { chain, user, menu } = setup({ extra: [refuseDelete(field, code)] });
    const dialog = await menu(LONG, 'Delete');
    await user.click(dialog.getByRole('button', { name: 'Delete' }));
    expect(await dialog.findByText(words)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
    expect(chain(LONG)).toBeDefined();
  });
});

describe('actions after the approval', () => {
  it('adds an e-mail to several people with a text, and says it in the list', async () => {
    const { chain, sent, user, edit, row } = setup();
    const dialog = await edit();
    expect(dialog.getByText('No actions on this path.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Add action' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    const action = within(dialog.getByRole('group', { name: 'Action 1' }));
    expect(await action.findByText('Choose an action.')).toBeInTheDocument();
    expect(action.getByText('Choose who gets it.')).toBeInTheDocument();

    await user.selectOptions(action.getByLabelText(/^Action/), 'Send an e-mail');
    expect(action.getByText(/an e-mail with fixed words and a link/)).toBeInTheDocument();
    await user.click(action.getByRole('checkbox', { name: 'Requester' }));
    await user.selectOptions(action.getByLabelText(/^People with a role/, { selector: 'select' }), 'hr_admin');
    await user.selectOptions(action.getByLabelText(/^Specific people/, { selector: 'select' }), MOCK_COLLEAGUE);
    await user.type(action.getByLabelText(/^Text in English/), 'Please plan the cover.');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();
    const stored: AfterAction = {
      kind: 'EMAIL',
      to: { requester: true, subject: false, manager: false, role_codes: ['hr_admin'], membership_ids: [MOCK_COLLEAGUE] },
      text_ar: null,
      text_en: 'Please plan the cover.',
    };
    expect(sent.at(-1)?.after_actions).toEqual([stored]);
    expect(chain(GENERAL).after_actions).toEqual([stored]);
    expect(row(GENERAL).getByText(/^Send an e-mail with a text to: Requester.*Role: HR admin.*Khalid Ali/)).toBeInTheDocument();
  });

  it('an edit of something else leaves them out of the save, so they stay', async () => {
    const { db, chain, sent, user, edit, row } = setup({ actions: [NOTICE] });
    db.members.find((one) => one.membership_id === MOCK_COLLEAGUE)!.status = 'SUSPENDED';
    const dialog = await edit();
    expect(row(GENERAL).getByText(/Khalid Ali.* is not an active user of the company and gets nothing/)).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Path name/), ' 2');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();
    expect(sent.at(-1)).not.toHaveProperty('after_actions');
    expect(chain(`${GENERAL} 2`).after_actions).toEqual([NOTICE]);
  });

  it('puts the refusal of a person who has left at the action, and takes the last action away', async () => {
    const { db, chain, sent, user, edit } = setup({ actions: [NOTICE] });
    db.members.find((one) => one.membership_id === MOCK_COLLEAGUE)!.status = 'SUSPENDED';
    const dialog = await edit();
    await user.click(dialog.getByRole('checkbox', { name: 'Employee concerned' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText(/^A person or role chosen here no longer exists/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Delete action 1' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();
    expect(sent.at(-1)?.after_actions).toEqual([]);
    expect(chain(GENERAL).after_actions).toEqual([]);
  });
});

describe('a violation report: the employee concerned must not know of it', () => {
  const NOT_TOLD = /^This request is a report about the employee concerned, so they are not told of it/;
  const report = (db: ApprovalsDb) => {
    Object.assign(db.types[0]!, { code: 'violation_report', module: 'discipline', kind: 'BUILT_IN' });
  };
  const toSubject: AfterAction = { kind: 'NOTICE', to: { subject: true }, text_ar: null, text_en: null };

  it('the actions of a path neither offer nor list him, and a stored action for him alone asks for somebody else', async () => {
    const { chain, user, edit, row } = setup({ prepare: report, actions: [toSubject, { ...toSubject, to: { subject: true, manager: true } }] });
    const dialog = await edit();
    expect(row(GENERAL).getByText('Send a notification to: nobody')).toBeInTheDocument();
    expect(row(GENERAL).getByText('Send a notification to: Direct manager of the employee concerned')).toBeInTheDocument();
    expect(dialog.getByText(NOT_TOLD)).toBeInTheDocument();
    expect(dialog.queryByRole('checkbox', { name: 'Employee concerned' })).not.toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('Choose who gets it.')).toBeInTheDocument();
    await user.click(dialog.getAllByRole('checkbox', { name: 'Requester' })[0]!);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await closed();
    expect(chain(GENERAL).after_actions!.map(({ to }) => [to.requester, to.subject, to.manager])).toEqual([
      [true, false, false],
      [false, false, true],
    ]);
  });

  it.each([true, false])('the tab "After approval" (violation report: %s)', async (isReport) => {
    setup({ tab: 'after', prepare: isReport ? report : undefined });
    await screen.findByRole('group', { name: 'Notify on rejection' });
    expect(screen.queryAllByRole('checkbox', { name: 'Employee concerned' })).toHaveLength(isReport ? 0 : 2);
    expect(screen.queryAllByText(NOT_TOLD)).toHaveLength(isReport ? 1 : 0);
  });
});

describe('a condition about a stored field that no request fills in', () => {
  it('keeps the name and the amount of the field in words, and offers it to no new condition', async () => {
    const { edit, row } = setup({
      // The server lists no stored field of a built-in type.
      extra: [http.get('*/v1/approvals/request-types/:id/condition-facts', () => HttpResponse.json({ facts: [], open_request_facts: false }))],
      prepare: (made) => {
        const type = made.types[0]!;
        made.forms[type.id] = { ...emptyForms(), draft: [{ key: 'f7', field_type: 'AMOUNT', label_ar: 'قيمة العهدة', label_en: 'Value of the items' }] };
        made.chains.find((one) => one.name === LONG)!.condition = { field: 'request.f7', op: 'gte', value: 250000 } as never;
      },
    });
    await screen.findByRole('button', { name: `Edit ${LONG}` });
    await waitFor(() => expect(row(LONG).getByText(/Value of the items.*2,500/)).toBeInTheDocument());
    expect(row(LONG).queryByText(/f7/)).toBeNull();
    const dialog = await edit(GENERAL);
    expect(dialog.queryByText(/Value of the items/)).toBeNull();
  });
});
