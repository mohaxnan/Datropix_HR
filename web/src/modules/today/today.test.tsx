import { screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createNotificationsDb, createNotificationsHandlers, type NotificationsDb } from '@/mocks/notificationsHandlers';
import { createTodayDb, createTodayHandlers, type TodayDb } from '@/mocks/todayHandlers';
import { renderScreen } from '@/test/fakeApi';
import { TodayPage } from './TodayPage';
import { isStale } from './todayUi';

function mockApi(configure?: (db: TodayDb, bell: NotificationsDb) => void) {
  const db = createTodayDb();
  const bell = createNotificationsDb();
  configure?.(db, bell);
  const requests: string[] = [];
  const client = createMockApiClient([...createTodayHandlers(db), ...createNotificationsHandlers(bell)]);
  client.use({
    onRequest({ request }) {
      const url = new URL(request.url);
      requests.push(`${request.method} ${url.pathname}${url.search}`);
    },
  });
  return { client, db, bell, requests };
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

  it('shows the bell\'s notifications and its unread number, and marks one read (T-0141, UAT L8)', async () => {
    const { client, bell } = mockApi();
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const alerts = card('alerts');
    const unreadBefore = bell.items.filter((item) => !item.read).length;
    expect(await within(alerts).findByText(`Unread: ${unreadBefore}`)).toBeInTheDocument();
    const list = within(alerts).getByRole('list', { name: 'Alerts' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(6);
    expect(within(alerts).getByRole('link', { name: 'All notifications' })).toHaveAttribute('href', '/notifications');

    const [first] = within(alerts).getAllByRole('button', { name: /^Mark as read: / });
    await user.click(first!);
    expect(await within(alerts).findByText(`Unread: ${unreadBefore - 1}`)).toBeInTheDocument();
    expect(bell.items.filter((item) => !item.read)).toHaveLength(unreadBefore - 1);
  });

  it('a row marked read while the board is refreshed ends as read (q1036-10)', async () => {
    const { client, bell } = mockApi();
    let release = () => {};
    const held = new Promise<void>((done) => (release = done));
    let posted = false;
    client.use({
      async onRequest({ request }) {
        if (request.method !== 'POST') return;
        posted = true;
        await held;
      },
    });
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const alerts = card('alerts');
    const marks = () => within(alerts).getAllByRole('button', { name: /^Mark as read: / });
    await within(alerts).findAllByRole('button', { name: /^Mark as read: / });
    const before = marks().length;
    await user.click(marks()[0]!);
    await waitFor(() => expect(posted).toBe(true));

    await user.click(screen.getByRole('button', { name: 'Refresh all' }));
    await waitFor(() => expect(marks()).toHaveLength(before));
    const unread = bell.items.filter((item) => !item.read).length;
    release();
    await waitFor(() => expect(bell.items.filter((item) => !item.read)).toHaveLength(unread - 1));
    await waitFor(() => expect(marks()).toHaveLength(before - 1));
  });

  it('keeps the row when marking read fails and says why', async () => {
    const { client } = mockApi();
    client.use({
      onRequest({ request }) {
        if (request.method === 'POST') throw new Error('offline');
      },
    });
    const { user } = renderScreen(<TodayPage />, { client, locale: 'en' });
    const alerts = card('alerts');
    const [first] = await within(alerts).findAllByRole('button', { name: /^Mark as read: / });
    await user.click(first!);
    expect(await within(alerts).findByRole('alert')).toBeInTheDocument();
    expect(within(alerts).getAllByRole('button', { name: /^Mark as read: / }).length).toBeGreaterThan(0);
  });

  it('shows the empty state of each section', async () => {
    const { client } = mockApi((db, bell) => {
      bell.items = [];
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
    for (const section of ['summary', 'documents', 'contracts', 'absences', 'people-events']) {
      expect(requests.filter((r) => r.startsWith(`GET /v1/today/${section}`)).length, section).toBeGreaterThanOrEqual(2);
    }
    expect(requests.filter((r) => r.startsWith('GET /v1/me/notifications?')).length).toBeGreaterThanOrEqual(2);
  });

  it('renders Arabic RTL strings', async () => {
    const { client } = mockApi();
    renderScreen(<TodayPage />, { client, locale: 'ar' });
    expect(await screen.findByRole('heading', { level: 1, name: 'اليوم' })).toBeInTheDocument();
    expect(await within(card('approvals')).findByText('بانتظاري: 2')).toBeInTheDocument();
    expect(await within(card('headcount')).findByText('الكيان الرئيسي: 30 موظف')).toBeInTheDocument();
    expect((await within(card('alerts')).findAllByRole('button', { name: /^تعليم كمقروء: / })).length).toBeGreaterThan(0);
  });
});

describe('a private leave on the board (T-0247)', () => {
  it.each([
    ['ar', /^إجازة من /, 'rtl'],
    ['en', /^Leave: /, 'ltr'],
  ] as const)('reads as the plain word, never the code (%s)', async (locale, line, dir) => {
    const { client } = mockApi();
    renderScreen(<TodayPage />, { client, locale });
    const leave = card('leave');
    expect(await within(leave).findByText(line)).toBeInTheDocument();
    expect(leave.textContent).not.toMatch(/private/i);
    expect(document.documentElement).toHaveAttribute('dir', dir);
  });
});

describe('isStale', () => {
  it('is false on the same civil day, true on another, false for a bad value', () => {
    expect(isStale('2026-12-11', '2026-12-11')).toBe(false);
    expect(isStale('2026-12-10', '2026-12-11')).toBe(true);
    expect(isStale('not a date', '2026-12-11')).toBe(false);
  });
});

