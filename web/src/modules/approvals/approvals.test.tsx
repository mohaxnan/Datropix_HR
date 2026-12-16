import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { renderScreen } from '@/test/fakeApi';
import { shortRef } from './approvalsForms';
import { InboxPage } from './InboxPage';
import { MyRequestsPage } from './MyRequestsPage';
import { RequestDetailPage } from './RequestDetailPage';
import { RequestTypeDesigner } from './designer/RequestTypeDesigner';
import { RequestTypesPage } from './RequestTypesPage';

const SESSION = http.get('*/v1/auth/session', () =>
  HttpResponse.json({
    user_id: '33333333-3333-4333-8333-333333333333',
    tenant_id: '11111111-1111-4111-8111-111111111111',
    membership_id: MOCK_ME,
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

function mockApi(extra: RequestHandler[] = [], options?: Parameters<typeof createApprovalsDb>[0]) {
  const db = createApprovalsDb(options);
  const client = createMockApiClient([...extra, SESSION, ...createApprovalsHandlers(db)]);
  return { client, db };
}

/** Screens that need "who am I" run inside the session provider (the real one, reading the mock session). */
function withSession(ui: ReactNode) {
  return <SessionProvider>{ui}</SessionProvider>;
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('My requests', () => {
  it('lists my requests by status and opens the request picker', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(withSession(<MyRequestsPage />), { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'My requests' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'My requests' });
    expect(within(table).getByRole('link', { name: 'Annual leave request' })).toBeInTheDocument();
    expect(within(table).getByText('In approval')).toBeInTheDocument();
    // The returned request carries its fix action in the row.
    expect(within(table).getByRole('button', { name: /^Edit and resubmit request #/ })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Closed' }));
    expect(await screen.findByText('No closed requests yet.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Open' }));

    // T-0147: a new request starts from the picker (`/requests/new`), not a dialog.
    await user.click(screen.getByRole('button', { name: 'New request' }));
    expect(window.location.pathname).toBe('/requests/new');
  });

  it('is in Arabic and shows the empty state', async () => {
    const { client } = mockApi([], { withRequests: false });
    renderScreen(withSession(<MyRequestsPage />), { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'طلباتي' })).toBeInTheDocument();
    expect(await screen.findByText('لا توجد طلبات مفتوحة.')).toBeInTheDocument();
  });

  it('shows the error state with a retry when the list fails', async () => {
    const { client } = mockApi([http.get('*/v1/approvals/requests', () => HttpResponse.error())]);
    renderScreen(withSession(<MyRequestsPage />), { client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });
});

describe('Request detail', () => {
  it('shows details, path and history, and resubmits a returned request', async () => {
    const { client, db } = mockApi();
    const returned = db.requests.find((r) => r.status === 'RETURNED')!;
    const { user } = renderScreen(withSession(<RequestDetailPage id={returned.id} />), { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: `Salary letter request · ${shortRef(returned.id)}` })).toBeInTheDocument();
    const history = screen.getByRole('region', { name: 'History' });
    // Status badge in the header + the history event.
    expect(screen.getAllByText('Returned for changes')).toHaveLength(2);
    expect(within(history).getByText('أرفق اسم البنك')).toBeInTheDocument();
    expect(within(history).getAllByRole('listitem')).toHaveLength(2);
    expect(screen.queryByRole('group', { name: 'Your decision' })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Edit and resubmit' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit and resubmit' });
    expect(within(dialog).getByLabelText('Value')).toHaveValue('bank');
    await user.clear(within(dialog).getByLabelText('Value'));
    await user.type(within(dialog).getByLabelText('Value'), 'Example Bank');
    await user.click(within(dialog).getByRole('button', { name: 'Submit request' }));
    expect(await screen.findByText('Your request was resubmitted.')).toBeInTheDocument();
    expect(returned).toMatchObject({ status: 'IN_APPROVAL', round: 2, facts: { purpose: 'Example Bank' } });
    expect(await screen.findByText('Resubmitted after changes')).toBeInTheDocument();
  });

  it('cancels my open request after confirming', async () => {
    const { client, db } = mockApi();
    const open = db.requests.find((r) => r.requester_membership_id === MOCK_ME && r.status === 'IN_APPROVAL')!;
    const { user } = renderScreen(withSession(<RequestDetailPage id={open.id} />), { client, locale: 'en' });
    const path = await screen.findByRole('region', { name: 'Approval path' });
    expect(within(path).getByRole('listitem', { current: 'step' })).toHaveTextContent('Step 1 — Direct manager');
    await user.click(screen.getByRole('button', { name: 'Cancel request' }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel this request?' });
    await user.click(within(dialog).getByRole('button', { name: 'Cancel request' }));
    expect(await screen.findByText('The request was cancelled.')).toBeInTheDocument();
    expect(open.status).toBe('CANCELLED');
  });

  it('does not reveal a request I cannot see', async () => {
    const { client } = mockApi();
    renderScreen(withSession(<RequestDetailPage id="00000000-0000-4000-8000-000000000000" />), { client, locale: 'en' });
    expect(await screen.findByText("This request doesn't exist or you can't see it.")).toBeInTheDocument();
  });
});

describe('Approvals inbox', () => {
  it('approves from the row, needs a reason to reject, and lists my decisions', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText('Past the time limit')).toBeInTheDocument();
    // T-0141 (UAT L5): the requester by name and employee number, not a short reference.
    expect(within(rows[0]!).getByText('Khalid Ali · EMP-0002')).toBeInTheDocument();

    const [late, onTime] = db.requests.filter((r) => r.requester_membership_id === MOCK_COLLEAGUE);
    await user.click(screen.getByRole('button', { name: `Approve request ${shortRef(late!.id)}` }));
    let dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Approve' }));
    expect(await screen.findByText('Your decision was recorded: approved.')).toBeInTheDocument();
    expect(late!.status).toBe('APPROVED');
    await waitFor(() => expect(within(table).getAllByRole('row')).toHaveLength(2));
    await waitFor(() => expect(within(table).getByRole('link', { name: 'Annual leave request' })).toHaveFocus());

    await user.click(screen.getByRole('button', { name: `Reject request ${shortRef(onTime!.id)}` }));
    dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Reject' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Busy season');
    await user.click(within(dialog).getByRole('button', { name: 'Reject' }));
    expect(await screen.findByText('Nothing waiting for you. Nice work!')).toBeInTheDocument();
    expect(onTime!.status).toBe('REJECTED');

    await user.click(screen.getByRole('button', { name: 'Decided' }));
    const decided = await screen.findByRole('table', { name: 'My decisions' });
    expect(within(decided).getAllByRole('row')).toHaveLength(3);
    expect(within(decided).getByText('Busy season')).toBeInTheDocument();
  });

  it('says so when someone else decided first (stale activation)', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    const late = db.requests.find((r) => r.requester_membership_id === MOCK_COLLEAGUE)!;
    late.activation += 5;
    await user.click(screen.getByRole('button', { name: `Approve request ${shortRef(late.id)}` }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Approve' }));
    expect(await within(dialog).findByText(/This request changed before your decision was saved/)).toBeInTheDocument();
  });

  it('on a phone each request is a card with its decision buttons, no table to swipe (T-0187)', async () => {
    const spy = vi.spyOn(window, 'matchMedia').mockImplementation(
      (query) => ({ matches: query === '(max-width: 639px)', media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
    try {
      const { client, db } = mockApi();
      const { user } = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
      const list = await screen.findByRole('list', { name: 'Requests waiting for my decision' });
      expect(screen.queryByRole('table')).toBeNull();
      const cards = within(list).getAllByRole('listitem');
      expect(cards).toHaveLength(2);
      expect(within(cards[0]!).getAllByRole('button').map((button) => button.textContent)).toEqual(['Approve', 'Return for changes', 'Reject']);
      expect(within(cards[0]!).getByText('Khalid Ali · EMP-0002')).toBeInTheDocument();
      expect(within(cards[0]!).getByText('Past the time limit')).toBeInTheDocument();

      const late = db.requests.find((r) => r.requester_membership_id === MOCK_COLLEAGUE)!;
      await user.click(within(cards[0]!).getByRole('button', { name: `Approve request ${shortRef(late.id)}` }));
      await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Approve' }));
      await waitFor(() => expect(within(list).getAllByRole('listitem')).toHaveLength(1));
      expect(late.status).toBe('APPROVED');
      await waitFor(() => expect(within(list).getByRole('link')).toHaveFocus());
    } finally {
      spy.mockRestore();
    }
  });

  it('delegates my approvals for a period and revokes it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Delegations' }));
    expect(await screen.findByText('No delegations.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Delegate my approvals' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delegate my approvals' });
    const to = within(dialog).getByLabelText(/^Delegate to/);
    await waitFor(() => expect(within(to).getAllByRole('option').length).toBeGreaterThan(1));
    // Myself is not offered.
    expect(within(to).queryByRole('option', { name: /Sara Ahmed/ })).not.toBeInTheDocument();
    expect(within(to).getByRole('option', { name: /^Khalid Ali · EMP-0002/ })).toBeInTheDocument();
    await user.selectOptions(to, MOCK_COLLEAGUE);
    // Starts today by default; end before the start is refused, a week later is fine.
    const start = (within(dialog).getByLabelText(/^From/) as HTMLInputElement).value;
    const end = new Date(Date.parse(`${start}T00:00:00Z`) + 7 * 86_400_000).toISOString().slice(0, 10);
    await user.clear(within(dialog).getByLabelText(/^To \(inclusive\)/));
    await user.type(within(dialog).getByLabelText(/^To \(inclusive\)/), '2020-01-01');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('The end date must be on or after the start date.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/^To \(inclusive\)/));
    await user.type(within(dialog).getByLabelText(/^To \(inclusive\)/), end);
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The delegation was saved.')).toBeInTheDocument();
    expect(db.delegations[0]).toMatchObject({ from_membership_id: MOCK_ME, to_membership_id: MOCK_COLLEAGUE, starts_on: start, ends_on: end });

    const table = screen.getByRole('table', { name: 'Delegations from or to me' });
    await user.click(within(table).getByRole('button', { name: 'Revoke delegation to Khalid Ali · EMP-0002' }));
    const confirm = await screen.findByRole('dialog', { name: 'Revoke this delegation?' });
    await user.click(within(confirm).getByRole('button', { name: 'Revoke' }));
    expect(await screen.findByText('The delegation was revoked.')).toBeInTheDocument();
    expect(within(table).getByText('Revoked')).toBeInTheDocument();
  });
});

describe('Admin: request types and approval paths', () => {
  it('creates a draft type from the list and refuses a duplicate name', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<RequestTypesPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New request type' }));
    const dialog = await screen.findByRole('dialog', { name: 'New request type' });
    await user.type(within(dialog).getByLabelText(/^Name \(Arabic\)/), 'طلب عام للموارد البشرية');
    await user.type(within(dialog).getByLabelText(/^Name \(English\)/), 'Request');
    await user.click(within(dialog).getByRole('button', { name: 'Create and open the designer' }));
    expect(await within(dialog).findByText('A request type with this name already exists.')).toBeInTheDocument();

    await user.clear(within(dialog).getByLabelText(/^Name \(Arabic\)/));
    await user.type(within(dialog).getByLabelText(/^Name \(Arabic\)/), 'طلب سيارة');
    await user.click(within(dialog).getByRole('button', { name: 'Create and open the designer' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/admin\/request-types\//));
    expect(db.types.at(-1)).toMatchObject({ name_ar: 'طلب سيارة', lifecycle: 'DRAFT', module: null });
    expect(db.types.at(-1)!.code).toMatch(/^c_/);
    expect(window.location.search).toBe('?tab=form');
  });

  it('hides the admin pages from users who cannot manage types', () => {
    const { client } = mockApi();
    renderScreen(<RequestTypesPage />, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.approvalsUse]) });
    expect(screen.getByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
  });

  it('builds an approval path with a condition and ordered steps', async () => {
    const { client, db } = mockApi();
    const typeId = db.types[1]!.id;
    window.history.replaceState(null, '', `/admin/request-types/${typeId}?tab=paths`);
    const { user } = renderScreen(<RequestTypeDesigner id={typeId} />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Salary letter request' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'Approval paths' });
    expect(within(table).getByText('No condition (applies to all requests)')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Add approval path' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add approval path' });
    expect(within(dialog).getByLabelText(/^Priority/)).toHaveValue('110');
    await user.type(within(dialog).getByLabelText(/^Path name/), 'Big amounts');

    await user.click(within(dialog).getByRole('button', { name: 'Add condition' }));
    await user.clear(within(dialog).getByLabelText('Field'));
    await user.type(within(dialog).getByLabelText('Field'), 'request.amount');
    await user.selectOptions(within(dialog).getByLabelText('Operator'), 'gte');
    await user.type(within(dialog).getByLabelText('Value'), '500000');

    await user.click(within(dialog).getByRole('button', { name: 'Add step' }));
    const step2 = within(dialog).getByRole('group', { name: 'Step 2' });
    await user.selectOptions(within(step2).getByLabelText('Approver'), 'ROLE');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
    await user.selectOptions(await within(step2).findByLabelText(/^A role/), 'hr_admin');
    // Move the HR step first.
    await user.click(within(dialog).getByRole('button', { name: 'Move step 2 up' }));
    expect(within(dialog).getByText('Step moved to position 1.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('Approval path added.')).toBeInTheDocument();
    const saved = db.chains.at(-1)!;
    expect(saved).toMatchObject({
      name: 'Big amounts',
      priority: 110,
      condition: { all: [{ field: 'request.amount', op: 'gte', value: 500000 }] },
      steps: [
        { actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' },
        { actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' },
      ],
    });
    expect(within(table).getByText('Applies when all of: request.amount at least 500000')).toBeInTheDocument();
  });

  it('never offers automatic approval on a money type and offers "no approver: skip" on earlier steps', async () => {
    const { client, db } = mockApi();
    // The built-in type becomes the loans type (T-0160: payroll, loans, end of service).
    Object.assign(db.types[0]!, { code: 'loan', module: 'loans' });
    const { user } = renderScreen(<RequestTypeDesigner id={db.types[0]!.id} />, { client, locale: 'en' });
    expect(await screen.findAllByText(/This is a money request/)).not.toHaveLength(0);
    await user.click(await screen.findByRole('button', { name: 'Edit المسار العام' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit المسار العام' });
    const options = (select: HTMLElement) => within(select).getAllByRole('option').map((option) => (option as HTMLOptionElement).value);
    // One step = the last: no automatic approval, no skip, and no "no approver: skip".
    expect(options(within(dialog).getByLabelText('If overdue'))).toEqual(['ESCALATE', 'DELEGATE']);
    expect(within(dialog).queryByLabelText('If no approver is found')).not.toBeInTheDocument();

    await user.click(within(dialog).getByRole('button', { name: 'Add step' }));
    const step1 = within(dialog).getByRole('group', { name: 'Step 1' });
    // An earlier step may skip on timeout but never approve; it may skip when nobody can decide it.
    expect(options(within(step1).getByLabelText('If overdue'))).toEqual(['ESCALATE', 'AUTO_SKIP', 'DELEGATE']);
    await user.selectOptions(within(step1).getByLabelText('If no approver is found'), 'SKIP');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const saved = db.chains.find((chain) => chain.name === 'المسار العام')!;
    expect(saved.steps[0]).toMatchObject({ actor: 'DIRECT_MANAGER', if_no_actor: 'SKIP' });
    expect(saved.steps[1]).not.toHaveProperty('if_no_actor');
  });

  it('shows the server priority clash on the field', async () => {
    const { client, db } = mockApi();
    // A built-in type opens on its approval paths (the old link of this page keeps working).
    const { user } = renderScreen(<RequestTypeDesigner id={db.types[0]!.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit المسار العام' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit المسار العام' });
    await user.clear(within(dialog).getByLabelText(/^Priority/));
    await user.type(within(dialog).getByLabelText(/^Priority/), '200');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('Another active path of this type already has this priority.')).toBeInTheDocument();
  });
});
