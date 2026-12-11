import { screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createTodayDb, createTodayHandlers, type TodayDb } from '@/mocks/todayHandlers';
import { renderScreen } from '@/test/fakeApi';
import { alertUrgency } from './AlertsCard';
import { TodayPage } from './TodayPage';
import { isStale } from './todayUi';

function mockApi(configure?: (db: TodayDb) => void) {
  const db = createTodayDb();
  configure?.(db);
  const requests: string[] = [];
  const client = createMockApiClient(createTodayHandlers(db));
  client.use({
    onRequest({ request }) {
      const url = new URL(request.url);
      requests.push(`${request.method} ${url.pathname}${url.search}`);
    },
  });
  return { client, db, requests };
}

function card(id: string) {
  return screen.getByTestId(`today-${id}`);
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('Today board', () => {
  it('shows every section with its counts (English)', async () => {
    const { client } = mockApi();
    renderScreen(<TodayPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Today' })).toBeInTheDocument();

    const approvals = card('approvals');
    expect(await within(approvals).findByText('Waiting for me: 2')).toBeInTheDocument();
    expect(within(approvals).getByText('Overdue: 1')).toBeInTheDocument();
    expect(within(approvals).getByText('2 requests are waiting for your decision, 1 of them overdue.')).toBeInTheDocument();
    expect(within(approvals).getByRole('link', { name: 'Approvals inbox' })).toHaveAttribute('href', '/approvals');

    const docs = card('documents');
    expect(await within(docs).findByText('Expired: 1')).toBeInTheDocument();
    expect(within(docs).getByText('Count: 2')).toBeInTheDocument();
    expect(within(docs).getByRole('link', { name: 'Sample Employee One' })).toHaveAttribute(
      'href',
      expect.stringMatching(/^\/people\/employees\//),
    );

    const contracts = card('contracts');
    expect(await within(contracts).findByText(/^Probation ends on/)).toBeInTheDocument();
    expect(within(contracts).getByText('In 4 days')).toBeInTheDocument();

    const leave = card('leave');
    expect(await within(leave).findByText('Today: 1')).toBeInTheDocument();
    expect(within(leave).getByText('Rest of the week: 1')).toBeInTheDocument();
    expect(within(leave).getByRole('heading', { level: 3, name: 'Rest of the week' })).toBeInTheDocument();
    expect(within(leave).getByRole('link', { name: 'Sample Employee Four' })).toBeInTheDocument();

    const hires = card('hires');
    expect(await within(hires).findByRole('link', { name: 'Sample Employee Five' })).toBeInTheDocument();
    expect(within(hires).getByRole('heading', { level: 3, name: 'Birthdays this week' })).toBeInTheDocument();
    expect(within(hires).getByRole('link', { name: 'Sample Employee Two' })).toBeInTheDocument();

    const headcount = card('headcount');
    expect(await within(headcount).findByText('Active employees: 42')).toBeInTheDocument();
    const chart = within(headcount).getByRole('list', { name: 'Headcount By legal entity' });
    expect(within(chart).getByText('Main entity: 30 employees')).toBeInTheDocument();
  });

  it('hides birthdays when the company has not enabled them', async () => {
    const { client } = mockApi((db) => {
      db.birthdaysEnabled = false;
    });
    renderScreen(<TodayPage />, { client, locale: 'en' });
    const hires = card('hires');
    expect(await within(hires).findByText('New: 1')).toBeInTheDocument();
    expect(within(hires).queryByText(/Birthdays/)).not.toBeInTheDocument();
  });

  it('switches the expiry window and asks the server for it', async () => {
    const { client, requests } = mockApi();
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const docs = card('documents');
    await within(docs).findByText('Count: 2');
    expect(within(docs).getByRole('button', { name: 'Within 30 days' })).toHaveAttribute('aria-pressed', 'true');

    await user.click(within(docs).getByRole('button', { name: 'Within 90 days' }));
    expect(await within(docs).findByText('Count: 4')).toBeInTheDocument();
    expect(within(docs).getByRole('button', { name: 'Within 90 days' })).toHaveAttribute('aria-pressed', 'true');
    expect(requests).toContain('GET /v1/today/documents?within_days=90');
  });

  it('groups the headcount chart by org unit, biggest first, naming the unassigned group', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const headcount = card('headcount');
    await within(headcount).findByText('Active employees: 42');
    await user.click(within(headcount).getByRole('button', { name: 'By org unit' }));
    const chart = within(headcount).getByRole('list', { name: 'Headcount By org unit' });
    const rows = within(chart).getAllByRole('listitem');
    expect(rows).toHaveLength(4);
    expect(rows[0]).toHaveTextContent('Operations: 24 employees');
    expect(rows[2]).toHaveTextContent('No org unit: 6 employees');
    expect(rows[3]).toHaveTextContent('Sales: 4 employees');
  });

  it('marks an alert read and dismisses another', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const alerts = card('alerts');
    expect(await within(alerts).findByText('Unread: 2')).toBeInTheDocument();
    expect(within(alerts).getAllByText('Urgent')).toHaveLength(2);
    expect(within(alerts).getByRole('link', { name: 'A request for Sample Employee Two is overdue for approval' })).toHaveAttribute(
      'href',
      expect.stringMatching(/^\/requests\//),
    );

    await user.click(within(alerts).getByRole('button', { name: 'Mark as read: Iqama of Sample Employee One has expired' }));
    expect(await within(alerts).findByText('Unread: 1')).toBeInTheDocument();
    expect(db.alerts[0]!.read).toBe(true);
    expect(within(alerts).queryByRole('button', { name: /^Mark as read: Iqama/ })).not.toBeInTheDocument();

    await user.click(
      within(alerts).getByRole('button', { name: 'Dismiss: A request for Sample Employee Two is overdue for approval' }),
    );
    await waitFor(() =>
      expect(within(alerts).queryByText('A request for Sample Employee Two is overdue for approval')).not.toBeInTheDocument(),
    );
    expect(within(alerts).getByText('Unread: 0')).toBeInTheDocument();
    expect(within(alerts).getByText('Alert dismissed.')).toBeInTheDocument();
    expect(db.alerts[1]!.dismissed).toBe(true);
    // Focus stays in the alert list after the row (and its button) went away.
    expect(within(alerts).getByRole('list', { name: 'Alerts' })).toHaveFocus();
  });

  it('keeps the alert when an action fails and says why', async () => {
    const { client } = mockApi((db) => {
      db.failures.alertActions = 500;
    });
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const alerts = card('alerts');
    await within(alerts).findByText('Unread: 2');
    await user.click(within(alerts).getByRole('button', { name: 'Dismiss: The contract of Sample Employee Five is ending' }));
    expect(await within(alerts).findByRole('alert')).toBeInTheDocument();
    expect(within(alerts).getByText('The contract of Sample Employee Five is ending')).toBeInTheDocument();
  });

  it('shows denied and error states per card, without blanking the others', async () => {
    const { client } = mockApi((db) => {
      db.failures.headcount = 403;
      db.failures.summary = 500;
    });
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    expect(await within(card('headcount')).findByText("You don't have access to this page")).toBeInTheDocument();
    expect(within(card('headcount')).queryByText(/Active employees/)).not.toBeInTheDocument();

    const approvals = card('approvals');
    expect(await within(approvals).findByRole('alert')).toBeInTheDocument();
    // Other sections still load.
    expect(await within(card('documents')).findByText('Expired: 1')).toBeInTheDocument();
    expect(within(card('approvals')).queryByRole('link', { name: 'Approvals inbox' })).toBeInTheDocument();

    await user.click(within(approvals).getByRole('button', { name: 'Try again' }));
    expect(await within(approvals).findByRole('alert')).toBeInTheDocument();
  });

  it('shows the empty state of each section', async () => {
    const { client } = mockApi((db) => {
      db.approvals = { pending_for_me: 0, overdue_for_me: 0 };
      db.documents = [];
      db.contracts = [];
      db.onLeaveToday = [];
      db.onLeaveRestOfWeek = [];
      db.newHires = [];
      db.birthdays = [];
      db.alerts = [];
      db.headcount = { total: 0, by_legal_entity: [], by_org_unit: [] };
    });
    renderScreen(<TodayPage />, { client, locale: 'en' });
    expect(await screen.findByText('No alerts. Anything that needs your attention will show here.')).toBeInTheDocument();
    expect(await screen.findByText('No requests are waiting for your approval.')).toBeInTheDocument();
    expect(await screen.findByText('No documents expire within 30 days.')).toBeInTheDocument();
    expect(await screen.findByText('No contracts or probation periods end within 90 days.')).toBeInTheDocument();
    expect(await screen.findByText('Nobody is on leave today or this week.')).toBeInTheDocument();
    expect(await screen.findByText('No new hires or birthdays this week.')).toBeInTheDocument();
    expect(await screen.findByText('No active employees yet. Add employees to see the split here.')).toBeInTheDocument();
  });

  it('flags a card whose day is over (page left open past midnight)', async () => {
    const yesterday = new Date(Date.now() - 2 * 86_400_000);
    const { client } = mockApi((db) => {
      db.now = () => yesterday;
    });
    renderScreen(<TodayPage />, { client, locale: 'en' });
    expect(await within(card('leave')).findByText(/^Data as of/)).toBeInTheDocument();
  });

  it('refreshes every card from the page button', async () => {
    const { client, requests } = mockApi();
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    await within(card('headcount')).findByText('Active employees: 42');
    const before = requests.filter((r) => r.startsWith('GET /v1/today/headcount')).length;
    await user.click(screen.getByRole('button', { name: 'Refresh all' }));
    await waitFor(() => expect(requests.filter((r) => r.startsWith('GET /v1/today/headcount')).length).toBe(before + 1));
    for (const section of ['alerts', 'summary', 'documents', 'contracts', 'absences', 'people-events']) {
      expect(requests.filter((r) => r.startsWith(`GET /v1/today/${section}`)).length, section).toBeGreaterThanOrEqual(2);
    }
  });

  it('renders Arabic RTL strings', async () => {
    const { client } = mockApi();
    renderScreen(<TodayPage />, { client, locale: 'ar' });
    expect(await screen.findByRole('heading', { level: 1, name: 'اليوم' })).toBeInTheDocument();
    expect(await within(card('approvals')).findByText('بانتظاري: 2')).toBeInTheDocument();
    expect(await within(card('headcount')).findByText('الكيان الرئيسي: 30 موظف')).toBeInTheDocument();
    expect(
      await within(card('alerts')).findByRole('button', { name: 'تعليم كمقروء: الإقامة للموظف موظف تجريبي أول منتهية' }),
    ).toBeInTheDocument();
  });
});

describe('isStale', () => {
  it('is false on the same civil day, true on another, false for a bad value', () => {
    expect(isStale('2026-12-11', '2026-12-11')).toBe(false);
    expect(isStale('2026-12-10', '2026-12-11')).toBe(true);
    expect(isStale('not a date', '2026-12-11')).toBe(false);
  });
});

describe('alertUrgency', () => {
  it('is urgent when passed or within 7 days, a warning within 30, info after', () => {
    expect(alertUrgency({ days_left: -2 })).toBe('CRITICAL');
    expect(alertUrgency({ days_left: 7 })).toBe('CRITICAL');
    expect(alertUrgency({ days_left: 30 })).toBe('WARNING');
    expect(alertUrgency({ days_left: 31 })).toBe('INFO');
  });
});
