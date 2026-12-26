import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { auditEvent, fields, page } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { AuditPage } from './AuditPage';
import {
  changeRows,
  defaultFilters,
  fieldLabelKey,
  startOfDayInstant,
  toQuery,
  validateFilters,
} from './auditModel';

// "Today" is fixed so the default 7-day range is predictable (Saudi time).
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] });
  vi.setSystemTime(new Date('2026-12-10T12:00:00.000Z'));
});
afterEach(() => vi.useRealTimers());

function api(overrides: Parameters<typeof fakeApi>[0] = {}) {
  return fakeApi({ 'GET /v1/audit/events': () => jsonResponse(200, page([auditEvent()])), ...overrides });
}

describe('Audit log screen', () => {
  it('asks for the last 7 days, newest first, 50 per page', async () => {
    const { client, requests } = api();
    renderScreen(<AuditPage />, { client, locale: 'en' });
    expect(await screen.findByRole('table', { name: 'Audit events, newest first' })).toBeInTheDocument();
    const query = requests[0]!.query;
    expect(query.get('from')).toBe('2026-12-03T21:00:00.000Z'); // 2026-12-04 00:00 Saudi time
    expect(query.get('to')).toBe('2026-12-10T21:00:00.000Z'); // end of 2026-12-10 Saudi time (exclusive)
    expect(query.get('limit')).toBe('50');
    expect(screen.getByLabelText('From date')).toHaveValue('2026-12-04');
    expect(screen.getByLabelText('To date')).toHaveValue('2026-12-10');
  });

  it('shows time, actor, action words and record type per row', async () => {
    const { client } = api();
    renderScreen(<AuditPage />, { client, locale: 'en' });
    const row = (await screen.findAllByRole('row'))[1]!;
    expect(within(row).getByText('Legal entity changed')).toBeInTheDocument();
    expect(within(row).getByText('Legal entity')).toBeInTheDocument();
    expect(within(row).getByText('33333333')).toHaveAttribute('dir', 'ltr');
    expect(within(row).getByRole('button', { name: /Open details: Legal entity changed/ })).toBeInTheDocument();
  });

  it('applies filters as API query parameters', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByLabelText(/Actor \(user ID\)/), '33333333-3333-4333-8333-333333333333');
    await user.selectOptions(screen.getByLabelText('Record type'), 'tenant_setting');
    await user.selectOptions(screen.getByLabelText('Action'), 'tenancy.setting.update');
    await user.click(screen.getByRole('button', { name: 'Apply' }));
    await waitFor(() => expect(requests).toHaveLength(2));
    const query = requests[1]!.query;
    expect(query.get('actor_user_id')).toBe('33333333-3333-4333-8333-333333333333');
    expect(query.get('entity_type')).toBe('tenant_setting');
    expect(query.get('action')).toBe('tenancy.setting.update');
  });

  it('rejects a malformed actor ID and an end date before the start', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByLabelText(/Actor \(user ID\)/), 'not-an-id');
    const to = screen.getByLabelText('To date');
    await user.clear(to);
    await user.type(to, '2026-12-01');
    await user.click(screen.getByRole('button', { name: 'Apply' }));
    expect(screen.getByLabelText(/Actor \(user ID\)/)).toHaveAccessibleDescription(/This isn't a valid ID\./);
    expect(to).toHaveAccessibleDescription('The end date must be on or after the start date.');
    expect(requests).toHaveLength(1);
  });

  it('empty: suggests a wider range; with filters, offers to clear them', async () => {
    const { client } = api({ 'GET /v1/audit/events': () => jsonResponse(200, page([])) });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    expect(await screen.findByText('No activity in this period. Try a wider date range.')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Action'), 'tenancy.setting.update');
    await user.click(screen.getByRole('button', { name: 'Apply' }));
    expect(await screen.findByText('No activity matches these filters.')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Clear filters' })).toHaveLength(2);
  });

  it('opens the detail dialog with before/after; credential markers become words', async () => {
    const event = auditEvent({
      before: fields({ name_en: 'Demo Trading', secret: '[REDACTED]' }),
      after: fields({ name_en: 'Demo Trading Co.', secret: '[CHANGED]' }),
      has_encrypted_values: true,
    });
    const { client } = api({ 'GET /v1/audit/events': () => jsonResponse(200, page([event])) });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: /Open details/ }));
    const dialog = await screen.findByRole('dialog', { name: /Legal entity changed/ });
    const secretRow = within(dialog).getByRole('row', { name: /secret/ });
    expect(within(secretRow).getByText('Hidden')).toBeInTheDocument();
    expect(within(secretRow).getByText('Changed (value not shown)')).toBeInTheDocument();
    expect(within(dialog).getByRole('row', { name: /name_en/ })).toHaveTextContent('Demo TradingDemo Trading Co.');
    expect(within(dialog).getByText(/protected personal values/)).toBeInTheDocument();
    expect(within(dialog).getByText('44444444-4444-4444-8444-444444444444')).toHaveAttribute('dir', 'ltr');
  });

  it('detail names fields by their screen label (code underneath) and shows one company-time timestamp', async () => {
    const event = auditEvent({
      action: 'tenancy.setting.update',
      entity_type: 'tenant_setting',
      before: fields({ 'general.timezone': 'Asia/Riyadh' }),
      after: fields({ 'general.timezone': 'Asia/Dubai' }),
    });
    const { client } = api({ 'GET /v1/audit/events': () => jsonResponse(200, page([event])) });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'ar' });
    await user.click(await screen.findByRole('button', { name: /عرض تفاصيل/ }));
    const dialog = await screen.findByRole('dialog');
    const row = within(dialog).getByRole('row', { name: /المنطقة الزمنية/ });
    expect(within(row).getByText('general.timezone')).toHaveAttribute('dir', 'ltr');
    // 06:14:05 UTC = 09:14:05 Saudi time; the raw UTC string is not printed.
    expect(within(dialog).getAllByText(/09:14:05/).length).toBeGreaterThan(0);
    expect(within(dialog).queryByText(/2026-12-09T06:14:05/)).not.toBeInTheDocument();
  });

  it('maps company-name and legal-entity field codes to their labels', () => {
    expect(fieldLabelKey('company_profile', 'display_name_ar')).toBe('company.field.name_ar');
    expect(fieldLabelKey('tenant_setting', 'company.display_name_en')).toBe('company.field.name_en');
    expect(fieldLabelKey('legal_entity', 'cr_number')).toBe('entities.field.cr_number');
    expect(fieldLabelKey('tenant_setting', 'security.mfa_policy')).toBe('settings.key.security_mfa_policy.label');
    expect(fieldLabelKey('something_new', 'x')).toBeNull();
  });

  it('shows an unknown action as its code, not an error', async () => {
    const { client } = api({
      'GET /v1/audit/events': () =>
        jsonResponse(200, page([auditEvent({ action: 'identity.user.invite', entity_type: 'user', actor_kind: 'SYSTEM', actor_user_id: null })])),
    });
    renderScreen(<AuditPage />, { client, locale: 'en' });
    expect(await screen.findByText('identity.user.invite')).toBeInTheDocument();
    expect(screen.getByText('System')).toBeInTheDocument();
  });

  it('names the invitation and deactivate codes of T-0093 part 3 in both languages, and filters by them', async () => {
    const events = [
      auditEvent({ id: '71111111-1111-4111-8111-111111111111', action: 'identity.invite.create', entity_type: 'user_invite' }),
      auditEvent({ id: '72222222-2222-4222-8222-222222222222', action: 'access.membership.deactivate', entity_type: 'user_membership' }),
      auditEvent({ id: '73333333-3333-4333-8333-333333333333', action: 'security_alert.membership.reactivate', entity_type: 'user_membership' }),
    ];
    const { client } = api({ 'GET /v1/audit/events': () => jsonResponse(200, page(events)) });
    const { unmount } = renderScreen(<AuditPage />, { client, locale: 'en' });
    let table = await screen.findByRole('table', { name: 'Audit events, newest first' });
    expect(await within(table).findByText('Invite a user')).toBeInTheDocument();
    expect(within(table).getByText('Deactivate a user')).toBeInTheDocument();
    expect(within(table).getByText('Security alert: user reactivated')).toBeInTheDocument();
    expect(within(table).getByText('Invitation')).toBeInTheDocument();
    expect(screen.getByRole('option', { name: 'Accept an invitation' })).toBeInTheDocument();
    unmount();
    renderScreen(<AuditPage />, { client });
    table = await screen.findByRole('table', { name: 'عمليات سجل التدقيق، الأحدث أولاً' });
    expect(await within(table).findByText('دعوة مستخدم')).toBeInTheDocument();
    expect(within(table).getByText('إيقاف مستخدم')).toBeInTheDocument();
    expect(within(table).getByText('تنبيه أمني: إعادة تفعيل مستخدم')).toBeInTheDocument();
  });

  it('loads more with the cursor and focuses the first new row', async () => {
    const older = auditEvent({ id: '77777777-7777-4777-8777-777777777777', action: 'tenancy.setting.update', entity_type: 'tenant_setting' });
    const { client, requests } = api({
      'GET /v1/audit/events': (request) =>
        request.query.get('cursor') === 'next'
          ? jsonResponse(200, page([older]))
          : jsonResponse(200, page([auditEvent()], 'next')),
    });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Load more' }));
    const newButton = await screen.findByRole('button', { name: /Open details: Setting changed/ });
    await waitFor(() => expect(newButton).toHaveFocus());
    expect(requests[1]!.query.get('from')).toBe(requests[0]!.query.get('from'));
    expect(screen.getByText("That's everything.")).toBeInTheDocument();
  });

  it('drops a "load more" answer that arrives after the filters changed (QA #187 F1)', async () => {
    const first = auditEvent();
    const stale = auditEvent({ id: '77777777-7777-4777-8777-777777777777', action: 'tenancy.company_profile.update', entity_type: 'company_profile' });
    const filtered = auditEvent({ id: '88888888-8888-4888-8888-888888888888', action: 'tenancy.setting.update', entity_type: 'tenant_setting' });
    let releaseMore: () => void = () => undefined;
    const moreArrived = new Promise<void>((resolve) => (releaseMore = resolve));
    const { client } = api({
      'GET /v1/audit/events': async (request) => {
        if (request.query.get('cursor') === 'next') {
          await moreArrived;
          return jsonResponse(200, page([stale]));
        }
        return request.query.get('action')
          ? jsonResponse(200, page([filtered]))
          : jsonResponse(200, page([first], 'next'));
      },
    });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Load more' }));
    expect(screen.getByRole('button', { name: 'Loading more…' })).toBeDisabled();

    await user.selectOptions(screen.getByLabelText('Action'), 'tenancy.setting.update');
    await user.click(screen.getByRole('button', { name: 'Apply' }));
    expect(await screen.findByRole('button', { name: /Open details: Setting changed/ })).toBeInTheDocument();

    releaseMore();
    await moreArrived;
    // Let the stale response settle; it must not touch the new list.
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.getAllByRole('row')).toHaveLength(2); // header + the filtered event only
    expect(screen.queryByRole('button', { name: /Open details: Legal entity changed/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Company details changed/ })).not.toBeInTheDocument();
    expect(screen.getByText("That's everything.")).toBeInTheDocument();
  });

  it('403 → denied page without filters or data', async () => {
    const { client } = api({ 'GET /v1/audit/events': () => errorResponse(403, 'FORBIDDEN') });
    renderScreen(<AuditPage />, { client });
    expect(await screen.findByRole('heading', { name: 'لا تملك صلاحية لعرض هذه الصفحة' })).toBeInTheDocument();
    expect(screen.queryByRole('form')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('المنفّذ (معرّف المستخدم)')).not.toBeInTheDocument();
  });

  it('server error keeps the filters usable and offers retry', async () => {
    const { client } = api({
      'GET /v1/audit/events': (_r, call) => (call === 0 ? errorResponse(500, 'INTERNAL') : jsonResponse(200, page([auditEvent()]))),
    });
    const { user } = renderScreen(<AuditPage />, { client, locale: 'en' });
    expect(await screen.findByRole('alert')).toHaveTextContent('A system error occurred');
    expect(screen.getByLabelText('Action')).toBeEnabled();
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('table')).toBeInTheDocument();
  });
});

describe('audit model', () => {
  it('default range is 7 days including today', () => {
    expect(defaultFilters('2026-12-10')).toMatchObject({ from: '2026-12-04', to: '2026-12-10' });
  });

  it('day boundaries are Saudi midnight in UTC; the end date is inclusive on screen', () => {
    expect(startOfDayInstant('2026-12-10')).toBe('2026-12-09T21:00:00.000Z');
    expect(toQuery({ actor: '', entityType: '', action: '', from: '2026-12-31', to: '2026-12-31' })).toEqual({
      from: '2026-12-30T21:00:00.000Z',
      to: '2026-12-31T21:00:00.000Z',
    });
  });

  it('validates the actor UUID and date order', () => {
    expect(validateFilters({ actor: 'x', entityType: '', action: '', from: '2026-12-02', to: '2026-12-01' })).toEqual({
      actor: 'invalid_uuid',
      to: 'to_before_from',
    });
    expect(validateFilters({ actor: '', entityType: '', action: '', from: '', to: '' })).toEqual({});
  });

  it('lists each changed field once', () => {
    expect(changeRows({ before: null, after: { a: 1 } })).toEqual([
      { field: 'a', before: undefined, after: 1, hasBefore: false, hasAfter: true },
    ]);
    expect(changeRows({ before: { a: 1, b: 2 }, after: { b: 3 } }).map((r) => r.field)).toEqual(['a', 'b']);
  });
});
