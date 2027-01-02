import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb, MOCK_LEGAL_ENTITIES, MOCK_ORG_UNITS } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { ALL_REPORTS, createReportsDb, createReportsHandlers, XLSX_TYPE } from '@/mocks/reportsHandlers';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { REPORT_PATHS, reportCodeOf, reportSlug } from './paths';
import { filtersQuery, formatMinutes, formatSar, formatX100, readFilters, validateFilters } from './reportsModel';

vi.setConfig({ testTimeout: 20_000 });
// The pages are nested lazy chunks (shell → reports route → report); the first import of each is slow in jsdom.
configure({ asyncUtilTimeout: 8_000 });

type Code = (typeof ALL_REPORTS)[number];

function mockApi({ allowed = [...ALL_REPORTS], extra = [] }: { allowed?: Code[]; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  const requests: URL[] = [];
  const spy = http.all('*', ({ request }) => {
    requests.push(new URL(request.url));
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...extra,
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession())),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
    ...createReportsHandlers(createReportsDb({ people, payroll, allowed })),
  ]);
  return { client, people, payroll, requests };
}

function open(path: string, locale: 'ar' | 'en' = 'ar', api = mockApi()) {
  window.history.replaceState(null, '', path);
  return { ...renderScreen(<App />, { client: api.client, locale }), ...api };
}

function spyDownloads() {
  const saved: Blob[] = [];
  vi.spyOn(URL, 'createObjectURL').mockImplementation((blob) => {
    saved.push(blob as Blob);
    return 'blob:report';
  });
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
  const clicks = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
  return { saved, clicks };
}

const reportCalls = (requests: URL[], slug: string) => requests.filter((url) => url.pathname === `/v1/reports/${slug}`);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('reports model', () => {
  it('maps codes to paths and back', () => {
    expect(reportSlug('EXPIRING_DOCUMENTS')).toBe('expiring-documents');
    expect(REPORT_PATHS.report('EOS_LIABILITY')).toBe('/reports/eos-liability');
    for (const code of ALL_REPORTS) expect(reportCodeOf(reportSlug(code))).toBe(code);
    expect(reportCodeOf('salaries')).toBeNull();
  });

  it('keeps filters in the URL and drops malformed values', () => {
    const filters = {
      from: '2026-11-01',
      to: '2026-11-30',
      legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id,
      org_unit_id: MOCK_ORG_UNITS[1]!.id,
      within_days: 60,
    };
    const query = filtersQuery(filters);
    expect(query).toBe(`?from=2026-11-01&to=2026-11-30&entity=${filters.legal_entity_id}&unit=${filters.org_unit_id}&within=60`);
    expect(readFilters(query)).toEqual({ ...filters, as_of: undefined, run_id: undefined });
    expect(readFilters('?from=11/01/2026&entity=x&within=999&run=not-a-uuid')).toEqual({
      from: undefined,
      to: undefined,
      as_of: undefined,
      legal_entity_id: undefined,
      org_unit_id: undefined,
      within_days: undefined,
      run_id: undefined,
    });
    expect(filtersQuery({})).toBe('');
  });

  it('validates the filter form', () => {
    expect(validateFilters({ from: '2026-12-10', to: '2026-12-01' })).toEqual({ ok: false, errors: { to: 'filters.fromAfterTo' } });
    expect(validateFilters({ within_days: '0' })).toEqual({ ok: false, errors: { within_days: 'filters.withinRange' } });
    expect(validateFilters({ within_days: '1.5' }).ok).toBe(false);
    const ok = validateFilters({ from: '2026-12-01', to: '2026-12-01', within_days: '365', legal_entity_id: '' });
    expect(ok).toEqual({
      ok: true,
      filters: { from: '2026-12-01', to: '2026-12-01', as_of: undefined, legal_entity_id: undefined, org_unit_id: undefined, within_days: 365 },
    });
  });

  it('formats halalas, x100 values and minutes without floating point', () => {
    expect(formatSar(123_456_789)).toBe('1,234,567.89');
    expect(formatSar(-5)).toBe('-0.05');
    expect(formatSar(0)).toBe('0.00');
    expect(formatX100(2_150)).toBe('21.5');
    expect(formatX100(-300)).toBe('-3');
    expect(formatX100(25)).toBe('0.25');
    expect(formatX100(6_429)).toBe('64.29');
    expect(formatMinutes(485)).toBe('8:05');
  });
});

describe('/reports catalog', () => {
  it('lists only the reports the user may open, grouped, one line each', async () => {
    open('/reports', 'ar', mockApi({ allowed: ['HEADCOUNT', 'PAYROLL', 'LOANS'] }));
    expect(await screen.findByRole('heading', { level: 1, name: 'التقارير' })).toBeInTheDocument();
    const people = await screen.findByRole('region', { name: 'الموظفون' });
    expect(within(people).getByRole('link', { name: 'عدد الموظفين' })).toHaveAttribute('href', '/reports/headcount');
    const money = screen.getByRole('region', { name: 'المال' });
    expect(within(money).getAllByRole('link').map((link) => link.textContent)).toEqual(['تقرير مسير الرواتب', 'السلف القائمة']);
    const main = screen.getByRole('main');
    expect(within(main).queryByRole('region', { name: 'الوقت والإجازات' })).not.toBeInTheDocument();
    expect(within(main).queryByRole('link', { name: 'المخالفات والجزاءات' })).not.toBeInTheDocument();
    expect(within(main).getAllByRole('link')).toHaveLength(3);
  });

  it('shows the denied state when the user may open no report (403)', async () => {
    open('/reports', 'en', mockApi({ allowed: [] }));
    expect(await screen.findByRole('heading', { name: /permission|access/i })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Headcount' })).not.toBeInTheDocument();
  });

  it('shows an empty state when the catalog is empty', async () => {
    const api = mockApi({ extra: [http.get('*/v1/reports', () => HttpResponse.json({ items: [] }))] });
    open('/reports', 'en', api);
    expect(await screen.findByText('No reports available to you')).toBeInTheDocument();
  });

  it('is in the main menu', async () => {
    open('/reports');
    const nav = await screen.findAllByRole('navigation', { name: 'القائمة الرئيسية' });
    expect(within(nav[0]!).getByRole('link', { name: 'مركز التحليلات' })).toHaveAttribute('aria-current', 'page');
  });
});

describe('report pages', () => {
  it.each(ALL_REPORTS.filter((code) => code !== 'PAYROLL'))('%s renders in English with a table and Export', async (code) => {
    const { requests } = open(REPORT_PATHS.report(code), 'en');
    expect(await screen.findByRole('link', { name: 'All reports' })).toHaveAttribute('href', '/reports');
    expect(await screen.findAllByRole('table')).not.toHaveLength(0);
    expect(screen.getByRole('button', { name: 'Export to Excel' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Print' })).toBeInTheDocument();
    expect(reportCalls(requests, reportSlug(code))).toHaveLength(1);
    // Tables scroll inside their own focusable region (phones), never the page.
    for (const table of screen.getAllByRole('table')) {
      const region = table.closest('[role="region"]');
      expect(region).toHaveClass('overflow-x-auto');
      expect(region).toHaveAttribute('tabindex', '0');
    }
  });

  it('headcount: tiles, a bar per department and the filters sent from the URL', async () => {
    const entity = MOCK_LEGAL_ENTITIES[0]!.id;
    const { requests } = open(`/reports/headcount?as_of=2026-12-01&entity=${entity}`);
    expect(await screen.findByRole('heading', { level: 1, name: 'عدد الموظفين' })).toBeInTheDocument();
    const tiles = await screen.findByRole('region', { name: 'عدد الموظفين' });
    expect(within(tiles).getByText('إجمالي الموظفين')).toBeInTheDocument();
    const chart = screen.getByRole('list', { name: 'الموظفون حسب الإدارة' });
    expect(within(chart).getAllByRole('listitem').length).toBeGreaterThan(0);
    expect(within(chart).getAllByText(/^.+: \d+$/).length).toBeGreaterThan(0);
    const call = reportCalls(requests, 'headcount')[0]!;
    expect(call.searchParams.get('as_of')).toBe('2026-12-01');
    expect(call.searchParams.get('legal_entity_id')).toBe(entity);
    expect(call.searchParams.has('org_unit_id')).toBe(false);
    expect(screen.getByLabelText('في تاريخ')).toHaveValue('2026-12-01');
    // The empty-filter hint names the default of this report; the movement month is a month name.
    expect(screen.getByLabelText('في تاريخ')).toHaveAccessibleDescription('اتركه فارغًا ليكون اليوم.');
    expect(screen.getByLabelText('من تاريخ')).toHaveAccessibleDescription('اتركه فارغًا ليكون أول الشهر قبل 11 شهرًا.');
    const movement = screen.getByRole('table', { name: 'التعيينات والمغادرون شهريًا' });
    expect(within(movement).getByRole('rowheader', { name: 'ديسمبر 2026' })).toBeInTheDocument();
  });

  it('applying the filters writes them into the URL and reloads the report', async () => {
    const { user, requests } = open('/reports/discipline');
    await screen.findByRole('region', { name: 'المخالفات والجزاءات' });
    await user.type(screen.getByLabelText('من تاريخ'), '2026-11-01');
    await user.type(screen.getByLabelText('إلى تاريخ'), '2026-11-30');
    await user.selectOptions(await screen.findByLabelText('الإدارة'), MOCK_ORG_UNITS[2]!.id);
    await user.click(screen.getByRole('button', { name: 'عرض التقرير' }));
    await waitFor(() => expect(window.location.search).toBe(`?from=2026-11-01&to=2026-11-30&unit=${MOCK_ORG_UNITS[2]!.id}`));
    await waitFor(() => expect(reportCalls(requests, 'discipline')).toHaveLength(2));
    const last = reportCalls(requests, 'discipline')[1]!;
    expect(last.searchParams.get('from')).toBe('2026-11-01');
    expect(last.searchParams.get('org_unit_id')).toBe(MOCK_ORG_UNITS[2]!.id);
  });

  it('checks the period before asking the server', async () => {
    const { user, requests } = open('/reports/attendance');
    await screen.findByRole('region', { name: 'الحضور والانصراف' });
    await user.type(screen.getByLabelText('من تاريخ'), '2026-12-10');
    await user.type(screen.getByLabelText('إلى تاريخ'), '2026-12-01');
    await user.click(screen.getByRole('button', { name: 'عرض التقرير' }));
    expect(await screen.findByText('تاريخ البداية بعد تاريخ النهاية.')).toBeInTheDocument();
    expect(window.location.search).toBe('');
    expect(reportCalls(requests, 'attendance')).toHaveLength(1);
  });

  it('explains a period the server rejects (400)', async () => {
    open('/reports/attendance?from=2026-12-10&to=2026-12-01');
    expect(await screen.findByRole('alert')).toHaveTextContent('لم يقبل النظام هذه المرشحات');
  });

  it('shows the empty state when nothing matches', async () => {
    open('/reports/loans?unit=0a000000-0000-4000-8000-000000000099');
    expect(await screen.findByText('لا توجد بيانات')).toBeInTheDocument();
  });

  it('shows the denied state on a report the user may not open', async () => {
    open('/reports/eos-liability', 'en', mockApi({ allowed: ['HEADCOUNT'] }));
    expect(await screen.findByRole('heading', { name: /permission|access/i })).toBeInTheDocument();
  });

  it('expiring documents: Arabic plural forms and words for expired / today', async () => {
    open('/reports/expiring-documents?within=30');
    const table = await screen.findByRole('table', { name: 'الوثائق المنتهية أو القريبة من الانتهاء' });
    expect(within(table).getByText('منتهية منذ 5 أيام')).toBeInTheDocument();
    expect(within(table).getByText('تنتهي اليوم')).toBeInTheDocument();
    expect(within(table).getByText('بعد 20 يومًا')).toBeInTheDocument();
    expect(screen.getByText(/خلال 30 يومًا من/)).toBeInTheDocument();
  });

  it('eos liability: money from halalas and the verification warning', async () => {
    open('/reports/eos-liability', 'en');
    const table = await screen.findByRole('table', { name: 'Liability per employee' });
    expect(within(table).getAllByText('10,000.00').length).toBeGreaterThan(0);
    expect(screen.getByText(/awaiting legal verification/)).toBeInTheDocument();
    expect(within(table).getByText('No annual leave type')).toBeInTheDocument();
    expect(within(table).getByText('A formula in the pay cannot be worked out: counted with the amount entered')).toBeInTheDocument();
    expect(within(table).getAllByText('6 years, 9 months, 11 days').length).toBeGreaterThan(0);
  });

  it('eos liability: service length with Arabic number agreement', async () => {
    open('/reports/eos-liability');
    const table = await screen.findByRole('table', { name: 'الالتزام لكل موظف' });
    expect(within(table).getAllByText('6 سنوات و9 أشهر و11 يومًا').length).toBeGreaterThan(0);
  });
});

/** The seven reports with an entity filter, and the other filters each one offers (label → parameter and value). */
const FILTERED: Array<{ code: Code; others: Array<[label: string, param: string, value: string]> }> = [
  { code: 'HEADCOUNT', others: [['On', 'as_of', '2026-11-30'], ['From', 'from', '2026-10-01'], ['To', 'to', '2026-11-30']] },
  { code: 'ATTENDANCE', others: [['From', 'from', '2026-11-01'], ['To', 'to', '2026-11-30']] },
  { code: 'LEAVE', others: [['On', 'as_of', '2026-11-30'], ['From', 'from', '2026-01-01']] },
  { code: 'EXPIRING_DOCUMENTS', others: [['Within (days)', 'within_days', '45']] },
  { code: 'LOANS', others: [] },
  { code: 'DISCIPLINE', others: [['From', 'from', '2026-11-01'], ['To', 'to', '2026-11-30']] },
  { code: 'EOS_LIABILITY', others: [['On', 'as_of', '2026-11-30']] },
];

it('what the company forgave has its own column beside what was repaid (T-0279 S4)', async () => {
  const api = mockApi();
  open('/reports/loans', 'en', api);
  const table = await screen.findByRole('table', { name: 'Loans per employee' });
  const heads = within(table).getAllByRole('columnheader').map((cell) => cell.textContent);
  expect(heads.slice(heads.indexOf('Repaid'), heads.indexOf('Repaid') + 2)).toEqual(['Repaid', 'Forgiven']);
  expect(within(table).getAllByRole('row').some((row) => row.textContent!.includes('2,000.003,000.001,000.00'))).toBe(true);
});

describe('loans not paid out yet (T-0193)', () => {
  it('have their own figure beside what is owed', async () => {
    open('/reports/loans', 'en');
    const tiles = within(await screen.findByRole('region', { name: 'Outstanding loans' }));
    expect(tiles.getByText('Waiting for payout', { selector: 'dt' }).nextElementSibling).toHaveTextContent('6,000.00');
    const table = screen.getByRole('table', { name: 'Loans per employee' });
    expect(within(table).getByRole('columnheader', { name: 'Waiting for payout' })).toBeInTheDocument();
    expect(within(table).getAllByRole('row').at(-1)).toHaveTextContent(/0\.00\s*6,000\.00/);
  });

  it('are not mentioned when the server does not count them apart', async () => {
    const { data } = await mockApi().client.GET('/v1/reports/loans');
    const { awaiting_payout_total: unpaid, ...report } = data!;
    expect(unpaid).toBe(600_000);
    const before = http.get('*/v1/reports/loans', () => HttpResponse.json(report));
    open('/reports/loans', 'en', mockApi({ extra: [before] }));
    expect(await screen.findByRole('table', { name: 'Loans per employee' })).toBeInTheDocument();
    expect(screen.queryByText('Waiting for payout')).toBeNull();
  });
});

describe('the chosen filters reach the report and the file (T-0187)', () => {
  const entity = MOCK_LEGAL_ENTITIES[1]!;
  // A department of this entity in the mock data (T-0191).
  const unit = MOCK_ORG_UNITS[4]!;
  const forms = () => screen.getAllByRole('form', { name: 'Report filters' });
  const params = (url: URL) => Object.fromEntries(url.searchParams);

  it('covers every report but the payroll one, which is filtered by its run', () => {
    expect(FILTERED.map((item) => item.code).sort()).toEqual(ALL_REPORTS.filter((code) => code !== 'PAYROLL').sort());
  });

  it.each(FILTERED)('$code: the entity alone, then every filter, then none', async ({ code, others }) => {
    const { clicks } = spyDownloads();
    const { user, requests } = open(REPORT_PATHS.report(code), 'en');
    const slug = reportSlug(code);
    /** Applies with `button`, then checks the query of the new report request and of the file. */
    async function expectSent(button: string, expected: Record<string, string>) {
      const screens = reportCalls(requests, slug).length;
      await user.click(screen.getByRole('button', { name: button }));
      await waitFor(() => expect(reportCalls(requests, slug)).toHaveLength(screens + 1));
      expect(params(reportCalls(requests, slug).at(-1)!)).toEqual(expected);
      const files = clicks.mock.calls.length;
      await user.click(screen.getByRole('button', { name: 'Export to Excel' }));
      await waitFor(() => expect(clicks).toHaveBeenCalledTimes(files + 1));
      expect(params(reportCalls(requests, `${slug}/xlsx`).at(-1)!)).toEqual(expected);
      expect(forms()).toHaveLength(1);
      await waitFor(() => expect(screen.getByLabelText('Legal entity')).toHaveValue(expected.legal_entity_id ?? ''));
    }

    await screen.findByRole('option', { name: entity.name_en });
    await user.selectOptions(screen.getByLabelText('Legal entity'), entity.id);
    await expectSent('Show report', { legal_entity_id: entity.id });

    for (const [label, , value] of others) {
      await user.clear(screen.getByLabelText(label));
      await user.type(screen.getByLabelText(label), value);
    }
    await user.selectOptions(await screen.findByLabelText('Department'), await screen.findByRole('option', { name: unit.name_en }));
    await expectSent('Show report', {
      legal_entity_id: entity.id,
      org_unit_id: unit.id,
      ...Object.fromEntries(others.map(([, param, value]) => [param, value])),
    });

    await expectSent('Clear filters', {});
  });

  it('choosing "all entities" again takes the entity out, and keeps the rest', async () => {
    const { user, requests } = open(`/reports/loans?entity=${entity.id}&unit=${unit.id}`, 'en');
    await screen.findByRole('option', { name: entity.name_en });
    await user.selectOptions(screen.getByLabelText('Legal entity'), '');
    await user.click(screen.getByRole('button', { name: 'Show report' }));
    await waitFor(() => expect(reportCalls(requests, 'loans')).toHaveLength(2));
    expect(params(reportCalls(requests, 'loans')[1]!)).toEqual({ org_unit_id: unit.id });
  });
});

describe('the departments of the chosen entity (T-0191)', () => {
  // Mock data: the first entity has people in Human Resources, the second one only in Operations and Riyadh.
  const [first, second] = [MOCK_LEGAL_ENTITIES[0]!, MOCK_LEGAL_ENTITIES[1]!];
  const [head, hr, , operations, riyadh] = MOCK_ORG_UNITS;
  const unitCalls = (requests: URL[]) =>
    requests.filter((url) => url.pathname === '/v1/people/org-units').map((url) => url.searchParams.get('legal_entity_id'));
  const department = () => screen.getByLabelText('Department');
  const names = () => within(department()).getAllByRole('option').map((option) => option.textContent);
  const sorted = (...units: Array<{ name_en: string } | undefined>) => ['All departments', ...units.map((unit) => unit!.name_en).sort()];
  const REMOVED = /not one of this entity's departments/;

  it('asks for them when an entity is chosen and when it changes, and for all without one', async () => {
    const { user, requests } = open('/reports/loans', 'en');
    await screen.findByRole('option', { name: second.name_en });
    await waitFor(() => expect(names()).toEqual(sorted(...MOCK_ORG_UNITS)));
    await user.selectOptions(screen.getByLabelText('Legal entity'), second.id);
    await waitFor(() => expect(names()).toEqual(sorted(head, operations, riyadh)));
    await user.selectOptions(screen.getByLabelText('Legal entity'), first.id);
    await waitFor(() => expect(names()).toContain(hr!.name_en));
    await user.selectOptions(screen.getByLabelText('Legal entity'), '');
    await waitFor(() => expect(names()).toEqual(sorted(...MOCK_ORG_UNITS)));
    expect(unitCalls(requests)).toEqual([null, second.id, first.id, null]);
    expect(screen.queryByText(REMOVED)).toBeNull();
  });

  it('keeps a department the new entity has; takes out one it does not have, and says so', async () => {
    const { user, requests } = open('/reports/loans', 'en');
    await screen.findByRole('option', { name: second.name_en });
    await screen.findByRole('option', { name: head!.name_en });
    await user.selectOptions(department(), head!.id);
    await user.selectOptions(screen.getByLabelText('Legal entity'), second.id);
    await waitFor(() => expect(names()).toEqual(sorted(head, operations, riyadh)));
    expect(department()).toHaveValue(head!.id);
    expect(screen.queryByText(REMOVED)).toBeNull();

    await user.selectOptions(screen.getByLabelText('Legal entity'), '');
    await screen.findByRole('option', { name: hr!.name_en });
    await waitFor(() => expect(department()).toBeEnabled());
    await user.selectOptions(department(), hr!.id);
    await user.selectOptions(screen.getByLabelText('Legal entity'), second.id);
    const message = await screen.findByText(REMOVED);
    expect(message.closest('[role="status"]')).not.toBeNull();
    expect(department()).toHaveValue('');
    await user.click(screen.getByRole('button', { name: 'Show report' }));
    await waitFor(() => expect(reportCalls(requests, 'loans')).toHaveLength(2));
    expect(Object.fromEntries(reportCalls(requests, 'loans')[1]!.searchParams)).toEqual({ legal_entity_id: second.id });
    expect(screen.queryByText(REMOVED)).toBeNull();
  });

  it('a late answer for an earlier entity does not replace the list of the present one', async () => {
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    let answered = false;
    const slow = http.get('*/v1/people/org-units', async ({ request }) => {
      if (new URL(request.url).searchParams.get('legal_entity_id') !== first.id) return undefined;
      await gate;
      answered = true;
      return HttpResponse.json({ items: [hr] });
    });
    const { user } = open('/reports/loans', 'en', mockApi({ extra: [slow] }));
    await screen.findByRole('option', { name: second.name_en });
    await user.selectOptions(screen.getByLabelText('Legal entity'), first.id);
    expect(department()).toBeDisabled();
    await user.selectOptions(screen.getByLabelText('Legal entity'), second.id);
    await waitFor(() => expect(names()).toEqual(sorted(head, operations, riyadh)));
    await user.selectOptions(department(), riyadh!.id);
    release();
    await waitFor(() => expect(answered).toBe(true));
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(names()).toEqual(sorted(head, operations, riyadh));
    expect(department()).toHaveValue(riyadh!.id);
    expect(screen.queryByText(REMOVED)).toBeNull();
  });

  it('a link with a department of another entity: it leaves the URL and the report, with the message', async () => {
    const { requests } = open(`/reports/loans?entity=${second.id}&unit=${hr!.id}`);
    expect(await screen.findByText(/ليست من إدارات هذا الكيان/)).toBeInTheDocument();
    expect(window.location.search).toBe(`?entity=${second.id}`);
    await waitFor(() =>
      expect(Object.fromEntries(reportCalls(requests, 'loans').at(-1)!.searchParams)).toEqual({ legal_entity_id: second.id }),
    );
  });

  it('payroll: the entity beside the run decides the departments too', async () => {
    const { user, requests } = open(`/reports/payroll?entity=${first.id}&unit=${hr!.id}`, 'en');
    await screen.findByRole('option', { name: hr!.name_en });
    expect(department()).toHaveValue(hr!.id);
    await user.selectOptions(screen.getByLabelText('Legal entity'), await screen.findByRole('option', { name: second.name_en }));
    expect(await screen.findByText(REMOVED)).toBeInTheDocument();
    expect(window.location.search).toBe(`?entity=${second.id}`);
    expect(names()).toEqual(sorted(head, operations, riyadh));
    expect(unitCalls(requests)).toEqual([first.id, second.id]);
  });

  it('says when the departments of the entity cannot be loaded, and keeps the choice', async () => {
    const failing = http.get('*/v1/people/org-units', ({ request }) =>
      new URL(request.url).searchParams.has('legal_entity_id')
        ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 })
        : undefined,
    );
    const { user } = open('/reports/loans', 'en', mockApi({ extra: [failing] }));
    await screen.findByRole('option', { name: second.name_en });
    await screen.findByRole('option', { name: hr!.name_en });
    await user.selectOptions(department(), hr!.id);
    await user.selectOptions(screen.getByLabelText('Legal entity'), second.id);
    await waitFor(() => expect(department()).toHaveAccessibleDescription("Could not load this entity's departments."));
    expect(department()).toBeEnabled();
    expect(department()).toHaveValue(hr!.id);
    expect(screen.queryByText(REMOVED)).toBeNull();
  });
});

describe('export to Excel', () => {
  it('downloads the workbook with the same filters, showing progress', async () => {
    const { saved, clicks } = spyDownloads();
    const { user, requests } = open('/reports/loans?entity=' + MOCK_LEGAL_ENTITIES[0]!.id);
    const button = await screen.findByRole('button', { name: 'تصدير Excel' });
    await screen.findByRole('table', { name: 'السلف لكل موظف' });
    await user.click(button);
    await waitFor(() => expect(clicks).toHaveBeenCalledTimes(1));
    expect(saved[0]!.type).toBe(XLSX_TYPE);
    expect((clicks.mock.contexts[0] as HTMLAnchorElement).download).toMatch(/^loans-\d{4}-\d{2}-\d{2}\.xlsx$/);
    const xlsx = requests.find((url) => url.pathname === '/v1/reports/loans/xlsx')!;
    expect(xlsx.searchParams.get('legal_entity_id')).toBe(MOCK_LEGAL_ENTITIES[0]!.id);
  });

  it('shows the busy text while exporting and the error when it fails', async () => {
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const failing = http.get('*/v1/reports/leave/xlsx', async () => {
      await gate;
      return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'req-42', details: [] } }, { status: 500 });
    });
    const { user } = open('/reports/leave', 'en', mockApi({ extra: [failing] }));
    await screen.findByRole('table', { name: 'Balances per employee' });
    await user.click(screen.getByRole('button', { name: 'Export to Excel' }));
    expect(await screen.findByRole('button', { name: 'Exporting…' })).toBeDisabled();
    release();
    expect(await screen.findByText('req-42')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Export to Excel' })).toBeEnabled();
  });
});

describe('payroll report', () => {
  /** This month's run, calculated: it has amounts but is not approved. */
  async function calculatedRun({ client, payroll }: ReturnType<typeof mockApi>) {
    const run = payroll.runs.find((item) => item.status === 'DRAFT')!;
    await client.POST('/v1/payroll/runs/{run_id}/calculate', { params: { path: { run_id: run.id } } });
    return run;
  }

  it('asks for a run first, then shows the run picked (kept in the URL)', async () => {
    const api = mockApi();
    const run = await calculatedRun(api);
    const { user, requests } = open('/reports/payroll', 'ar', api);
    expect(await screen.findByText('اختر مسيرًا')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'تصدير Excel' })).toBeDisabled();
    expect(reportCalls(requests, 'payroll')).toHaveLength(0);
    const picker = await screen.findByLabelText('المسير');
    await waitFor(() => expect(picker).toBeEnabled());
    // Run months read as month names, never the raw "YYYY-MM".
    expect(within(picker).queryByText(/\d{4}-\d{2}/)).toBeNull();
    await user.selectOptions(picker, run.id);
    await waitFor(() => expect(new URLSearchParams(window.location.search).get('run')).toBe(run.id));
    expect(await screen.findByRole('table', { name: 'الرواتب لكل موظف' })).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'صافي الرواتب حسب الإدارة' })).toBeInTheDocument();
    expect(screen.getByText('هذا المسير لم يُعتمد بعد، والأرقام قد تتغير.')).toBeInTheDocument();
    expect(reportCalls(requests, 'payroll')[0]!.searchParams.get('run_id')).toBe(run.id);
    expect(screen.getByRole('button', { name: 'تصدير Excel' })).toBeEnabled();
  });

  it("shows the company's own item names, and the code only when two items share a name (T-0168)", async () => {
    const api = mockApi();
    const run = await calculatedRun(api);
    const slips = api.payroll.payslips.get(run.id)!;
    const phone = slips.flatMap((slip) => slip.lines).find((line) => line.code === 'PHONE')!;
    const first = open(`/reports/payroll?run=${run.id}`, 'ar', api);
    expect(await screen.findByRole('rowheader', { name: 'بدل الاتصال' })).toBeInTheDocument();
    expect(screen.queryByText('PHONE')).toBeNull();
    first.unmount();
    const own = api.payroll.components.find((item) => item.code === 'PHONE')!;
    api.payroll.components.push({ ...own, id: 'twin', code: 'PHONE_2' });
    slips.find((slip) => slip.lines.includes(phone))!.lines.push({ ...phone, code: 'PHONE_2' });
    open(`/reports/payroll?run=${run.id}`, 'ar', api);
    expect(await screen.findByRole('rowheader', { name: 'بدل الاتصال (PHONE)' })).toBeInTheDocument();
    expect(screen.getByRole('rowheader', { name: 'بدل الاتصال (PHONE_2)' })).toBeInTheDocument();
  });

  it('keeps the entity and the run when the department is applied or cleared, with one form (T-0187)', async () => {
    const api = mockApi();
    const run = await calculatedRun(api);
    const { user, requests } = open(`/reports/payroll?entity=${run.legal_entity_id}&run=${run.id}`, 'en', api);
    await user.selectOptions(await screen.findByLabelText('Department'), await screen.findByRole('option', { name: MOCK_ORG_UNITS[1]!.name_en }));
    await user.click(screen.getByRole('button', { name: 'Show report' }));
    await waitFor(() =>
      expect(Object.fromEntries(new URLSearchParams(window.location.search))).toEqual({ entity: run.legal_entity_id, unit: MOCK_ORG_UNITS[1]!.id, run: run.id }),
    );
    await waitFor(() => expect(reportCalls(requests, 'payroll').at(-1)!.searchParams.get('org_unit_id')).toBe(MOCK_ORG_UNITS[1]!.id));
    expect(screen.getAllByRole('form', { name: 'Report filters' })).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'Clear filters' }));
    await waitFor(() => expect(Object.fromEntries(new URLSearchParams(window.location.search))).toEqual({ entity: run.legal_entity_id, run: run.id }));
  });
});

describe('the leave report outside the private circle (T-0247)', () => {
  it.each([
    ['ar', 'حسب نوع الإجازة'],
    ['en', 'By leave type'],
  ] as const)('names the folded private total with the plain word (%s)', async (locale, caption) => {
    open('/reports/leave', locale);
    const table = await screen.findByRole('table', { name: caption });
    const word = locale === 'ar' ? 'إجازة' : 'Leave';
    expect(within(table).getByRole('rowheader', { name: word })).toBeInTheDocument();
    expect(table.textContent).not.toMatch(/private/i);
  });

  it('shows a half day in the days taken: 1.5, read from the hundredths (T-0253, q865-5)', async () => {
    const { people } = open('/reports/leave', 'en');
    const perEmployee = await screen.findByRole('table', { name: 'Balances per employee' });
    // The mock's second employee took one day and a half day: `taken_in_period_days` 1, `taken_in_period_x100` 150.
    const row = within(perEmployee).getByRole('rowheader', { name: new RegExp(people.employees[1]!.full_name_en!) }).closest('tr')!;
    expect(within(row).getAllByRole('cell').at(-1)).toHaveTextContent(/^1\.5$/);
    // The total per type sums the hundredths (8 employees: 13.5), not the whole days of each row (12).
    const byType = within(screen.getByRole('table', { name: 'By leave type' }));
    const total = byType.getByRole('rowheader', { name: 'Annual leave' }).closest('tr')!;
    expect(within(total).getAllByRole('cell').at(-1)).toHaveTextContent(/^13\.5$/);
  });
});
