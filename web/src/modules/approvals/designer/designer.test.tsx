import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { emptyForms } from '@/mocks/requestDesignerMock';
import { SessionProvider } from '@/modules/auth/session';
import { renderScreen } from '@/test/fakeApi';
import { NewRequestPage } from '../NewRequestPage';
import { RequestDetailPage } from '../RequestDetailPage';
import { RequestFormPage } from '../RequestFormPage';
import { RequestTypesPage } from '../RequestTypesPage';
import { fallbackKey } from './dryRunUi';
import { RequestTypeDesigner } from './RequestTypeDesigner';

configure({ asyncUtilTimeout: 8_000 });

const SESSION = http.get('*/v1/auth/session', () =>
  HttpResponse.json({
    user_id: '33333333-3333-4333-8333-333333333333',
    tenant_id: '11111111-1111-4111-8111-111111111111',
    membership_id: MOCK_ME,
    membership_kind: 'MEMBER',
    expires_at: '2030-01-01T00:00:00Z',
    idle_expires_at: '2030-01-01T00:00:00Z',
    csrf_token: 'test-csrf',
    memberships: [
      {
        tenant_id: '11111111-1111-4111-8111-111111111111',
        tenant_name_ar: 'شركة تجريبية',
        tenant_name_en: 'Demo Co.',
        role_codes: ['manager'],
        mfa_required: false,
      },
    ],
  }),
);

function mockApi() {
  const db = createApprovalsDb({ withRequests: false });
  const client = createMockApiClient([SESSION, ...createApprovalsHandlers(db)]);
  return { client, db };
}

const withSession = (ui: ReactNode) => <SessionProvider>{ui}</SessionProvider>;
const typeByName = (db: ReturnType<typeof mockApi>['db'], name: string) => db.types.find((type) => type.name_en === name)!;

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('Request types list (spec 10 §1)', () => {
  it('lists built-in and company types with status, and hides stopped types by default', async () => {
    const { client, db } = mockApi();
    typeByName(db, 'General HR request').enabled = false;
    const { user } = renderScreen(<RequestTypesPage />, { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: /request types/i });
    expect(within(table).getByRole('link', { name: 'Expense claim' })).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: 'Shift change request' })).toBeInTheDocument();
    expect(within(table).getByText('Built-in (Leave)')).toBeInTheDocument();
    expect(within(table).queryByRole('link', { name: 'General HR request' })).not.toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Status'), 'STOPPED');
    expect(await screen.findByRole('link', { name: 'General HR request' })).toBeInTheDocument();
  });
});

describe('Request type designer (spec 10 §3)', () => {
  it('adds a field, reorders it without drag, saves the draft and shows the unpublished bar', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'General HR request');
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'General HR request' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Form' })).toHaveAttribute('aria-selected', 'true');

    await user.click(screen.getByRole('button', { name: 'Add field' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Yes or no' }));
    const drawer = await screen.findByRole('dialog', { name: 'New field' });
    await user.click(within(drawer).getByRole('button', { name: 'Add field' }));
    expect(await within(drawer).findByText('Check the marked fields before saving.')).toBeInTheDocument();
    await user.type(within(drawer).getByLabelText(/^Label in Arabic/), 'هل يوجد مرفق ورقي؟');
    await user.type(within(drawer).getByLabelText(/^Label in English/), 'Paper copy?');
    await user.click(within(drawer).getByRole('button', { name: 'Add field' }));

    // Keyboard alternative to drag: the row menu moves it up.
    await user.click(await screen.findByRole('button', { name: 'Actions for field Paper copy?' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Move up' }));
    expect(await screen.findByText('“Paper copy?” moved to position 2.')).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: /Form.*unsaved changes/ })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Save draft' }));
    expect(await screen.findByText('Form draft saved. Publish it for employees to see it.')).toBeInTheDocument();
    const draft = db.forms[type.id]!.draft!;
    expect(draft.map((field) => field.key)).toEqual(['f1', 'f3', 'f2']);
    expect(draft[1]).toMatchObject({ field_type: 'YES_NO', label_en: 'Paper copy?' });
    expect(await screen.findByText('This type has unpublished changes. Employees see the published version.')).toBeInTheDocument();
  });

  it('a free text is read in a task only when HR allows it on that question (T-0230)', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'General HR request');
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add field' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Short text' }));
    const drawer = await screen.findByRole('dialog', { name: 'New field' });
    const allow = within(drawer).getByRole('checkbox', { name: 'Whoever does a task for this request may read the answer' });
    expect(allow).not.toBeChecked();
    expect(within(drawer).getByText(/a free text can hold private things/)).toBeInTheDocument();
    await user.type(within(drawer).getByLabelText(/^Label in Arabic/), 'ما المطلوب؟');
    await user.type(within(drawer).getByLabelText(/^Label in English/), 'What is needed?');
    await user.click(allow);
    await user.click(within(drawer).getByRole('button', { name: 'Add field' }));
    await user.click(await screen.findByRole('button', { name: 'Save draft' }));
    await screen.findByText('Form draft saved. Publish it for employees to see it.');
    const draft = db.forms[type.id]!.draft!;
    expect(draft.filter((field) => field.show_in_tasks).map((field) => field.label_en)).toEqual(['What is needed?']);
  });

  it('a built-in type takes no fields: stored ones are shown as not in use, and nothing asks them (T-0236)', async () => {
    const { client, db } = mockApi();
    const type = db.types.find((candidate) => candidate.module === 'leave')!;
    const field = { key: 'f1', field_type: 'SHORT_TEXT' as const, label_ar: 'رقم الرحلة', label_en: 'Trip number' };
    db.forms[type.id] = { ...emptyForms(), draft: [field] };
    const conditional = db.chains.find((chain) => chain.request_type_id === type.id && chain.condition)!;
    Object.assign(conditional, { condition: { field: 'request.f1', op: 'eq', value: 'A1' } });
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    const unused = await screen.findByRole('region', { name: 'Stored fields, not in use' });
    expect(within(unused).getByText('Trip number')).toBeInTheDocument();
    for (const name of ['Add field', 'Save draft', 'Publish changes', 'Discard changes']) {
      expect(screen.queryByRole('button', { name })).toBeNull();
    }
    await user.click(screen.getByRole('tab', { name: 'Test' }));
    expect(screen.queryByLabelText(/Trip number/)).toBeNull();
    // A path saved on such a field keeps its words and says that nobody fills it in.
    await user.click(screen.getByRole('tab', { name: 'Approval paths' }));
    expect(await screen.findByText(/Form › Trip number/)).toBeInTheDocument();
    expect(screen.getAllByText('The condition of this path depends on a field that is not in use.')).toHaveLength(1);
  });

  it('the employee concerned is told unless it is switched off (T-0236)', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'General HR request');
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=after`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    const approved = await screen.findByRole('group', { name: 'Notify on final approval' });
    const rejected = screen.getByRole('group', { name: 'Notify on rejection' });
    expect(within(approved).getByRole('checkbox', { name: 'Employee concerned' })).toBeChecked();
    const onReject = within(rejected).getByRole('checkbox', { name: 'Employee concerned' });
    expect(onReject).toBeChecked();
    await user.click(onReject);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await screen.findByText('Who is told after the decision was saved.');
    expect(type.after_approval).toMatchObject({ notify_subject_on_approve: true, notify_subject_on_reject: false });
    expect(onReject).not.toBeChecked();
  });

  it('blocks deleting a field a path condition uses, naming the path', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=form`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Actions for field Amount' }));
    await user.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete “Amount”' });
    expect(within(dialog).getByText(/used in the conditions of: مبلغ أكبر من 1,000 ر.س/)).toBeInTheDocument();
  });

  it('reviews and publishes a draft type as version 1', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Shift change request');
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Publish' }));
    const dialog = await screen.findByRole('dialog', { name: 'Review and publish “Shift change request”' });
    expect(await within(dialog).findByText('Nothing stops publishing.')).toBeInTheDocument();
    expect(within(dialog).getByText('“Period” added')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Publish version 1' }));
    expect(await screen.findByText('The new version is published. New requests use it from now on.')).toBeInTheDocument();
    expect(db.types.find((candidate) => candidate.id === type.id)!.lifecycle).toBe('PUBLISHED');
    expect(db.forms[type.id]!.published).toHaveLength(1);
  });

  it('shows how many employees the audience matches and tests the draft with a dry run', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=audience`);
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    expect(await screen.findByText('Matches 128 employees now')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Test' }));
    await user.selectOptions(await screen.findByLabelText(/^Expense type/), 'o1');
    await user.type(screen.getByLabelText(/^Amount/), '1500');
    await user.click(screen.getByRole('button', { name: 'Try it' }));
    expect(await screen.findByText('May submit')).toBeInTheDocument();
    expect(screen.getByText('مبلغ أكبر من 1,000 ر.س')).toBeInTheDocument();
    expect(screen.getByText('1 answer a real submit would refuse')).toBeInTheDocument();
  });

  it('says in the dry run which steps the system decides, and that it never approves money (T-0236)', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    for (const chain of db.chains.filter((candidate) => candidate.request_type_id === type.id)) {
      chain.steps = [
        { actor: 'AUTO_APPROVE', sla_days: 0, on_timeout: 'ESCALATE' },
        { actor: 'DIRECT_MANAGER', manager_level: 2, sla_days: 2, on_timeout: 'ESCALATE' },
        { actor: 'AUTO_REJECT', sla_days: 0, on_timeout: 'ESCALATE' },
        { actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' },
      ];
    }
    window.history.replaceState(null, '', `/admin/request-types/${type.id}?tab=test`);
    const { user, unmount } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.selectOptions(await screen.findByLabelText(/^Expense type/), 'o1');
    await user.type(screen.getByLabelText(/^Amount/), '1500');
    await user.click(screen.getByRole('button', { name: 'Try it' }));
    expect(await screen.findByText('The system approves this step automatically.')).toBeInTheDocument();
    expect(screen.getByText('The system rejects the request at this step; no steps follow.')).toBeInTheDocument();
    // After the rejection no step is listed.
    expect(screen.queryByText(/^Step 4/)).not.toBeInTheDocument();
    unmount();

    // A money type: the system's approval is held for the HR admin.
    Object.assign(type, { module: 'loans' });
    const again = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    // A built-in type asks no fields here.
    await again.user.click(await screen.findByRole('button', { name: 'Try it' }));
    expect(await screen.findByText(/The system can't approve this step/)).toBeInTheDocument();
    expect(screen.queryByText('The system approves this step automatically.')).not.toBeInTheDocument();
  });

  it('names a reporting line shorter than the level a step asks for', () => {
    const step = { actor: 'DIRECT_MANAGER', role_code: null, manager_level: 4, assignee_membership_id: null, assignee_role_code: 'hr_admin', assignee: null } as const;
    expect(fallbackKey({ ...step, fallback_reason: 'no_actor' })).toBe('no_manager');
    expect(fallbackKey({ ...step, fallback_reason: 'skipped' })).toBe('skipped_manager');
    expect(fallbackKey({ ...step, manager_level: 1, fallback_reason: 'no_actor' })).toBe('no_actor');
    expect(fallbackKey({ ...step, actor: 'AUTO_REJECT', manager_level: null, fallback_reason: 'auto_rejected' })).toBe('auto_rejected');
  });
});

describe('Employee: picker and generated form (spec 10 §5–§7)', () => {
  it('lists only the published types the user may submit, by category, with search', async () => {
    const { client } = mockApi();
    window.history.replaceState(null, '', '/requests/new');
    const { user } = renderScreen(withSession(<NewRequestPage />), { client, locale: 'en' });
    const finance = await screen.findByRole('region', { name: 'Finance' });
    expect(within(finance).getByRole('link', { name: /^Expense claim/ })).toHaveAttribute('href', expect.stringMatching(/^\/requests\/new\/c_seed/));
    expect(screen.getByRole('link', { name: /^Annual leave request/ })).toHaveAttribute('href', '/leave/mine');
    expect(screen.queryByRole('link', { name: /Shift change request/ })).not.toBeInTheDocument();
    await user.type(screen.getByLabelText('Search request types…'), 'expense');
    expect(await screen.findByText('1 result')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /^General HR request/ })).not.toBeInTheDocument();
  });

  it('says a draft type is not available when opened by its link', async () => {
    const { client, db } = mockApi();
    const draft = typeByName(db, 'Shift change request');
    renderScreen(withSession(<RequestFormPage code={draft.code} />), { client, locale: 'en' });
    expect(await screen.findByText('This request isn’t available to you.')).toBeInTheDocument();
  });

  it('an amount with a comma in the wrong place is refused, and it says how to write it', { timeout: 20_000 }, async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    const { user } = renderScreen(withSession(<RequestFormPage code={type.code} />), { client, locale: 'en' });
    await user.selectOptions(await screen.findByLabelText(/^Expense type/), 'o1');
    const amount = screen.getByLabelText(/^Amount/);
    for (const typed of ['12,50', '1,2500', ',50']) {
      await user.clear(amount);
      await user.type(amount, typed);
      await user.click(screen.getByRole('button', { name: 'Review request' }));
      expect(await screen.findByText('Enter a valid amount with at most two decimals, such as 1,250.50 or 12.50.')).toBeInTheDocument();
      await waitFor(() => expect(amount).toHaveFocus());
    }
  });

  it('checks answers, shows who decides, sends, and shows the answers to approvers', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    window.history.replaceState(null, '', `/requests/new/${type.code}`);
    const { user, unmount } = renderScreen(withSession(<RequestFormPage code={type.code} />), { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Expense claim' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    expect(await screen.findByText('Check the marked fields before saving.')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText(/^Expense type/)).toHaveFocus());

    await user.selectOptions(screen.getByLabelText(/^Expense type/), 'o1');
    await user.type(screen.getByLabelText(/^Amount/), '1,250');
    await user.type(screen.getByLabelText(/^Expense date/), '2026-12-10');
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    expect(await screen.findByRole('heading', { name: 'Review request' })).toBeInTheDocument();
    expect(screen.getByText('SAR 1,250.00')).toBeInTheDocument();
    expect(screen.getByText('Your request will go to:')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/requests\/[0-9a-f-]{36}$/));

    const request = db.requests.at(-1)!;
    // 1,250.00 > 1,000.00 → the three-step path (acceptance 1).
    expect(request.steps).toHaveLength(3);
    expect(request.answers).toMatchObject({ f1: 'o1', f2: 125_000, f3: '2026-12-10' });
    expect(request.facts).toMatchObject({ f1: 'o1', f2: 125_000 });
    expect(request.form_version).toBe(1);
    unmount();

    renderScreen(withSession(<RequestDetailPage id={request.id} />), { client, locale: 'en' });
    const answers = await screen.findByRole('region', { name: 'Request answers' });
    expect(within(answers).getByText('Transport')).toBeInTheDocument();
    expect(within(answers).getByText('SAR 1,250.00')).toBeInTheDocument();
    expect(within(answers).getByText('Form version 1')).toBeInTheDocument();
  });

  it('takes the two-step path for a small amount and then reports the 30-day limit', async () => {
    const { client, db } = mockApi();
    const type = typeByName(db, 'Expense claim');
    const { user, unmount } = renderScreen(withSession(<RequestFormPage code={type.code} />), { client, locale: 'en' });
    await user.selectOptions(await screen.findByLabelText(/^Expense type/), 'o2');
    await user.type(screen.getByLabelText(/^Amount/), '500');
    await user.type(screen.getByLabelText(/^Expense date/), '2026-12-09');
    await user.click(screen.getByRole('button', { name: 'Review request' }));
    await user.click(await screen.findByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.requests).toHaveLength(1));
    expect(db.requests[0]!.steps).toHaveLength(2);
    unmount();

    renderScreen(withSession(<RequestFormPage code={type.code} />), { client, locale: 'en' });
    expect(await screen.findByText(/You’ve reached the limit for this request\. You can submit again on/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Review request' })).toBeDisabled();
  });

  it('is in Arabic', async () => {
    const { client } = mockApi();
    renderScreen(withSession(<NewRequestPage />), { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'طلب جديد' })).toBeInTheDocument();
    expect(await screen.findByRole('link', { name: /^طلب تعويض مصروف/ })).toBeInTheDocument();
  });
});
