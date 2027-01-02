import { screen, waitFor } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { PermissionsProvider, UNKNOWN_PERMISSIONS, grantedPermissions } from '@/lib/permissions';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { approvalsApi } from './approvalsApi';
import { NewRequestPage } from './NewRequestPage';
import { RequestFormPage } from './RequestFormPage';

vi.setConfig({ testTimeout: 20_000 });

/** The server's built-in types: code, owning module. */
const BUILT_IN = [
  ['leave', 'leave'],
  ['attendance_correction', 'time'],
  ['short_absence', 'time'],
  ['overtime_request', 'time'],
  ['letter', 'letters'],
  ['loan', 'loans'],
  ['loan_change', 'loans'],
  ['leave_change', 'leave'],
  ['custody_request', 'custody'],
  ['business_trip', 'payroll'],
  ['flight_ticket', 'payroll'],
  ['payroll_run', 'payroll'],
  ['eos_settlement', 'eos'],
  ['discipline_penalty', 'discipline'],
  ['violation_report', 'discipline'],
] as const;

/** Every built-in type next to the company-defined ones of the mock. */
function setup() {
  const db = createApprovalsDb({ withRequests: false });
  const leave = db.types.find((type) => type.module === 'leave')!;
  db.types = db.types.filter((type) => type !== leave);
  BUILT_IN.forEach(([code, module], index) => {
    db.types.push({ ...leave, id: `1800000${index}-0000-4000-8000-000000000001`, code, module, name_ar: `نوع ${code}`, name_en: `Type ${code}` });
  });
  const session = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: db.me })));
  return { db, client: createMockApiClient([session, ...createApprovalsHandlers(db)]) };
}

type Api = ReturnType<typeof setup>;
function open(api: Api, path: string, locale: 'ar' | 'en' = 'en', permissions = UNKNOWN_PERMISSIONS) {
  window.history.replaceState(null, '', path);
  const code = /^\/requests\/new\/([^?]+)/.exec(path)?.[1];
  return renderScreen(
    <SessionProvider>
      <PermissionsProvider value={permissions}>{code ? <RequestFormPage code={code} /> : <NewRequestPage />}</PermissionsProvider>
    </SessionProvider>,
    { client: api.client, locale },
  );
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('built-in requests start from their module (T-0188)', () => {
  it('the picker offers a built-in type only with its own screen, and the form only for company types', async () => {
    const api = setup();
    open(api, '/requests/new');
    expect(await screen.findByRole('link', { name: /^Type leave/ })).toHaveAttribute('href', '/leave/mine');
    expect(screen.getByRole('link', { name: /^Type attendance_correction/ })).toHaveAttribute('href', '/time/attendance');
    expect(screen.getByRole('link', { name: /^Type short_absence/ })).toHaveAttribute('href', '/time/short-absences?ask=1');
    expect(screen.getByRole('link', { name: /^Type overtime_request/ })).toHaveAttribute('href', '/time/overtime-requests?ask=1');
    expect(screen.getByRole('link', { name: /^Type letter/ })).toHaveAttribute('href', '/letters/mine');
    expect(screen.getByRole('link', { name: /^Type loan$/ })).toHaveAttribute('href', '/loans/mine');
    expect(screen.getByRole('link', { name: /^Type custody_request/ })).toHaveAttribute('href', '/custody/mine');
    expect(screen.getByRole('link', { name: /^Type business_trip/ })).toHaveAttribute('href', '/trips/mine?ask=1');
    expect(screen.getByRole('link', { name: /^Type flight_ticket/ })).toHaveAttribute('href', '/tickets/mine?ask=1');
    for (const code of ['payroll_run', 'eos_settlement', 'discipline_penalty', 'violation_report', 'loan_change', 'leave_change']) {
      expect(screen.queryByText(`Type ${code}`)).not.toBeInTheDocument();
    }
    const forms = screen.getAllByRole('link').map((link) => link.getAttribute('href')!).filter((href) => href.startsWith('/requests/new/'));
    const companyCodes = api.db.types.filter((type) => type.module === null).map((type) => type.code);
    expect(forms.length).toBeGreaterThan(0);
    for (const href of forms) expect(companyCodes).toContain(href.replace('/requests/new/', ''));
  });

  it.each([
    ['leave', '/leave/mine'],
    ['attendance_correction', '/time/attendance'],
    ['short_absence', '/time/short-absences'],
    ['overtime_request', '/time/overtime-requests'],
    ['letter', '/letters/mine'],
    ['loan', '/loans/mine'],
    ['custody_request', '/custody/mine'],
    ['business_trip', '/trips/mine'],
    ['flight_ticket', '/tickets/mine'],
  ])('a direct link to %s leads to its own screen', async (code, screenPath) => {
    open(setup(), `/requests/new/${code}`);
    await waitFor(() => expect(window.location.pathname).toBe(screenPath));
    expect(screen.queryByRole('button', { name: 'Review request' })).not.toBeInTheDocument();
  });

  it.each([
    ['payroll_run', /sent for approval from its own page, after it is calculated/, '/payroll/runs'],
    ['eos_settlement', /settlement is sent for approval from its own page/, '/eos/settlements'],
    ['discipline_penalty', /when the violation is recorded/, '/discipline/violations'],
    ['violation_report', /sent from the page of violation reports/, '/discipline/reports?new=1'],
    ['loan_change', /starts on the page of the loan itself/, '/loans/mine'],
  ])('a direct link to %s says where it starts', async (code, text, href) => {
    open(setup(), `/requests/new/${code}`);
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Review request' })).not.toBeInTheDocument();
    const link = screen.queryByRole('link', { name: 'Open the page' });
    expect(link).toHaveAttribute('href', href);
  });

  it('gives no link to a page the person may not open', async () => {
    open(setup(), '/requests/new/payroll_run', 'ar', grantedPermissions(['approvals.request.submit']));
    expect(await screen.findByText('يُرسل طلب الموافقة على الرواتب من صفحة المسير نفسه بعد حسابه.')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'فتح الصفحة' })).not.toBeInTheDocument();
  });

  it('says so when the server refuses because the type starts in its module', async () => {
    // The list still calls it a company type, the server already knows better.
    const api = setup();
    const type = api.db.types.find((candidate) => candidate.module === null && candidate.lifecycle === 'PUBLISHED')!;
    delete api.db.forms[type.id];
    const { user } = open(api, `/requests/new/${type.code}`, 'ar');
    await user.click(await screen.findByRole('button', { name: 'مراجعة الطلب' }));
    const send = await screen.findByRole('button', { name: 'إرسال الطلب' });
    type.module = 'custody';
    await user.click(send);
    expect(await screen.findByRole('alert')).toHaveTextContent('لم يُرسل الطلب. هذا النوع يبدأ من صفحته الخاصة');
    expect(api.db.requests).toHaveLength(0);
  });

  it('the mock refuses every built-in type as the server does, for oneself and on behalf', async () => {
    const { client, db } = setup();
    for (const [code] of BUILT_IN) {
      for (const subject_ref of [null, '00000000-0000-4000-8000-000000000009']) {
        const { error, response } = await approvalsApi.submitRequest(client, { request_type_code: code, subject_ref });
        expect(response.status).toBe(400);
        expect(error?.error.details).toEqual([expect.objectContaining({ field: 'request_type_code', code: 'STARTS_IN_MODULE' })]);
      }
    }
    expect(db.requests).toHaveLength(0);
  });
});
