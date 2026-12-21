import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { fieldId } from '@/mocks/customFieldsMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from '../EmployeeFormPage';
import { EmployeesPage } from '../EmployeesPage';
import { DEFAULT_COLUMNS, saveColumns } from '../listModel';
import { DEFINITIONS_FRESH_MS, cachedFieldDefinitions, definitionsScope } from './fieldDefinitions';
import { fieldsApi } from './fieldsApi';
import {
  COLUMNS_MAX,
  type CustomField,
  capFieldColumns,
  creationPlan,
  customColumnsParam,
  fieldColumn,
  newEmployeeFields,
} from './fieldsModel';

// T-0238 slice 2: the company's fields when a person is added (D3), at most 20 field columns (q577-1),
// the definitions read once and shared (q577-3).
vi.setConfig({ testTimeout: 30_000 });

// The session the screens see: none by default; the company-switch test signs in to A, then to B (q584 B1).
const signedIn: { session: { tenant_id: string; membership_id: string } | null } = { session: null };
vi.mock('@/modules/auth/session', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => (signedIn.session ? { state: { status: 'signed-in', session: signedIn.session } } : null),
}));

const FILE = [PERMISSION.employeeRead, PERMISSION.employeeWrite];
const HR = grantedPermissions([...FILE, PERMISSION.personalRead, PERMISSION.personalWrite]);
const FILE_ONLY = grantedPermissions(FILE);
const SIZE = fieldId(1);
const HOUSING = fieldId(2);
const YEARS = fieldId(3);

const field = (part: Partial<CustomField>): CustomField => ({
  id: fieldId(9),
  field_type: 'TEXT',
  category: 'JOB',
  label_ar: 'س',
  label_en: 'x',
  required: false,
  position: 1,
  options: [],
  archived: false,
  value_count: 0,
  version: 1,
  ...part,
});

beforeEach(() => {
  signedIn.session = null;
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe('the rules', () => {
  it('asks the live fields this person may fill, in order; required ones he may not fill go to others', () => {
    const fields = [
      field({ id: 'b', position: 2, required: true }),
      field({ id: 'a', position: 1 }),
      field({ id: 'gone', position: 3, archived: true }),
      field({ id: 'p', position: 4, category: 'PERSONAL', required: true }),
      field({ id: 'q', position: 5, category: 'PERSONAL' }),
    ];
    const asWriter = newEmployeeFields(fields, FILE_ONLY.can);
    expect(asWriter.asked.map((one) => one.field_id)).toEqual(['a', 'b']);
    expect(asWriter.asked[0]).toMatchObject({ value: null, version: 0 });
    expect(asWriter.leftToOthers.map((one) => one.id)).toEqual(['p']);
    const asHr = newEmployeeFields(fields, HR.can);
    expect(asHr.asked.map((one) => one.field_id)).toEqual(['a', 'b', 'p', 'q']);
    expect(asHr.leftToOthers).toEqual([]);
  });

  it('demands every required field before saving and sends the filled ones as never set (version 0)', () => {
    const { asked } = newEmployeeFields(
      [field({ id: 'n', field_type: 'NUMBER', required: true }), field({ id: 't', position: 2 }), field({ id: 'y', position: 3, field_type: 'YES_NO' })],
      FILE_ONLY.can,
    );
    expect(creationPlan(asked, {})).toEqual({ values: [], errors: { n: 'fields.error.required' } });
    expect(creationPlan(asked, { n: 'abc' }).errors).toEqual({ n: 'fields.error.number' });
    expect(creationPlan(asked, { n: '٣', y: 'no' })).toEqual({
      values: [
        { field_id: 'n', value: { number: '3' }, expected_version: 0 },
        { field_id: 'y', value: { yes: false }, expected_version: 0 },
      ],
      errors: {},
    });
  });

  it('keeps at most 20 field columns, counting only the offered ones', () => {
    const ids = Array.from({ length: 23 }, (_, n) => fieldColumn(fieldId(100 + n)));
    const archived = fieldColumn(fieldId(99));
    const columns = ['name', archived, ...ids];
    const offered = ['name', ...ids];
    const capped = capFieldColumns(columns, offered);
    expect(capped).toEqual(['name', archived, ...ids.slice(0, COLUMNS_MAX)]);
    // What is shown is exactly what the server is asked for.
    expect(customColumnsParam(capped, offered).split(',')).toHaveLength(COLUMNS_MAX);
  });
});

describe('the cache of definitions (q577-3)', () => {
  const list = { items: [field({})] };

  it('reads once while fresh, again after a change or when old, and never keeps a failure', async () => {
    const { client, requests } = fakeApi({
      'GET /v1/people/custom-fields': (_, index) => (index === 1 ? jsonResponse(500, {}) : jsonResponse(200, list)),
      [`PUT /v1/people/custom-fields/${fieldId(9)}`]: () => jsonResponse(200, list.items[0]),
    });
    const reads = () => requests.filter((one) => one.method === 'GET').length;
    const first = await cachedFieldDefinitions(client, 'A', 1_000);
    expect(first.data).toEqual(list);
    await cachedFieldDefinitions(client, 'A', 2_000);
    expect(reads()).toBe(1);

    // Any change of a definition forgets it.
    await fieldsApi.update(client, fieldId(9), { label_ar: 'س', label_en: 'x', required: false, position: 1, options: [], expected_version: 1 } as never);
    const failed = await cachedFieldDefinitions(client, 'A', 3_000);
    expect(failed.response.ok).toBe(false);
    expect(reads()).toBe(2);
    // The failure was not kept.
    expect((await cachedFieldDefinitions(client, 'A', 3_100)).data).toEqual(list);
    expect(reads()).toBe(3);
    // Old → asked again.
    await cachedFieldDefinitions(client, 'A', 3_100 + DEFINITIONS_FRESH_MS);
    expect(reads()).toBe(4);
  });

  it('never serves one company the cached fields of another after a switch (q584 B1)', async () => {
    const companyA = { items: [field({ id: fieldId(301), label_ar: 'حقل الشركة أ', label_en: 'Field of A' })] };
    const companyB = { items: [field({ id: fieldId(302), label_ar: 'حقل الشركة ب', label_en: 'Field of B' })] };
    const { client, requests } = fakeApi({
      'GET /v1/people/custom-fields': (_, index) => jsonResponse(200, index === 0 ? companyA : companyB),
    });
    const reads = () => requests.filter((one) => one.path === '/v1/people/custom-fields').length;
    const scopeA = definitionsScope({ tenant_id: 'tenant-a', membership_id: 'member-a' });
    const scopeB = definitionsScope({ tenant_id: 'tenant-b', membership_id: 'member-b' });
    expect((await cachedFieldDefinitions(client, scopeA, 1_000)).data).toEqual(companyA);
    expect((await cachedFieldDefinitions(client, scopeB, 1_001)).data).toEqual(companyB);
    expect(reads()).toBe(2);
    // B's list is kept for B; it replaced A's, so going back to A asks the server again.
    await cachedFieldDefinitions(client, scopeB, 1_002);
    expect(reads()).toBe(2);
    await cachedFieldDefinitions(client, scopeA, 1_003);
    expect(reads()).toBe(3);
  });

  it('the add-employee form asks the new company for its fields right after a company switch (q584 B1)', async () => {
    const db = createPeopleDb({ count: 4 });
    let asked = 0;
    const client = createMockApiClient([
      http.get('*/v1/people/custom-fields', () => {
        asked += 1;
        if (asked === 1) return undefined;
        return HttpResponse.json({ items: [field({ id: fieldId(302), label_ar: 'حقل الشركة ب', label_en: 'Field of B' })] });
      }),
      ...createPeopleHandlers(db),
    ]);
    signedIn.session = { tenant_id: 'tenant-a', membership_id: 'member-a' };
    const inA = renderScreen(<EmployeeFormPage />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByLabelText(/Years of experience/)).toBeInTheDocument();
    inA.unmount();

    signedIn.session = { tenant_id: 'tenant-b', membership_id: 'member-b' };
    renderScreen(<EmployeeFormPage />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByLabelText(/Field of B/)).toBeInTheDocument();
    expect(screen.queryByLabelText(/Years of experience/)).toBeNull();
    expect(asked).toBe(2);
  });

  it('opening the employee list again does not ask for the definitions again', async () => {
    const db = createPeopleDb({ count: 4 });
    let asked = 0;
    const client = createMockApiClient([
      http.get('*/v1/people/custom-fields', () => {
        asked += 1;
        return undefined;
      }),
      ...createPeopleHandlers(db),
    ]);
    const first = renderScreen(<EmployeesPage />, { client, permissions: HR });
    await screen.findByRole('table');
    first.unmount();
    renderScreen(<EmployeesPage />, { client, permissions: HR });
    await screen.findByRole('table');
    expect(asked).toBe(1);
  });
});

describe('the column picker (q577-1)', () => {
  it('says that 20 field columns is the most and closes the rest once 20 are shown', async () => {
    const db = createPeopleDb({ count: 4 });
    for (let n = 0; n < 22; n += 1) {
      db.customFields.fields.push(field({ id: fieldId(200 + n), label_ar: `حقل ${n + 1}`, label_en: `Field ${n + 1}`, position: 10 + n }));
    }
    const all = db.customFields.fields.map((one) => fieldColumn(one.id));
    // An older choice of 25 field columns: only the first 20 are shown and asked.
    saveColumns(undefined, [...DEFAULT_COLUMNS, ...all]);
    let sent = '';
    const client = createMockApiClient([
      http.get('*/v1/people/employees', ({ request }) => {
        sent = new URL(request.url).searchParams.get('custom_columns') ?? '';
        return undefined;
      }),
      ...createPeopleHandlers(db),
    ]);
    const { user } = renderScreen(<EmployeesPage />, { client, permissions: HR, locale: 'en' });
    await screen.findByRole('table');
    await waitFor(() => expect(sent.split(',')).toHaveLength(COLUMNS_MAX));
    expect(screen.queryByRole('columnheader', { name: 'Field 17' })).toBeInTheDocument();
    expect(screen.queryByRole('columnheader', { name: 'Field 18' })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Columns' }));
    const group = screen.getByRole('group', { name: 'Extra fields' });
    expect(within(group).getByText(`At most ${COLUMNS_MAX} extra-field columns are shown; hide one to choose another.`)).toBeInTheDocument();
    expect(within(group).getByRole('checkbox', { name: 'Field 18' })).toBeDisabled();

    // Hiding one opens the others again.
    await user.click(screen.getByRole('checkbox', { name: 'Field 1' }));
    await waitFor(() => expect(within(screen.getByRole('group', { name: 'Extra fields' })).getByRole('checkbox', { name: 'Field 18' })).toBeEnabled());
  });
});

describe('adding an employee (D3, q577-2)', () => {
  async function fillPerson(user: ReturnType<typeof renderScreen>['user']) {
    await screen.findByRole('heading', { level: 1, name: 'Add employee' });
    await user.type(screen.getByLabelText(/First name \(Arabic\)/), 'سالم');
    await user.type(screen.getByLabelText(/Family name \(Arabic\)/), 'التجريبي');
    await user.type(screen.getByLabelText(/First name \(English\)/), 'Salem');
    await user.type(screen.getByLabelText(/Family name \(English\)/), 'Altajribi');
    await user.selectOptions(screen.getByLabelText(/^Gender/), 'MALE');
    await user.type(screen.getByLabelText(/ID \/ iqama number/), '1000000009');
    await user.type(screen.getByLabelText(/Employee number/), 'E9101');
    await user.type(screen.getByLabelText(/Start date/), '2026-01-04');
    await waitFor(() => expect(screen.getAllByRole('option', { name: 'Example Trading Co.' }).length).toBeGreaterThan(0));
    await user.selectOptions(screen.getByLabelText(/Legal entity/), MOCK_LEGAL_ENTITIES[0]!.id);
  }

  it('asks the company fields, refuses an empty required one, then saves the person and his values', async () => {
    const db = createPeopleDb({ count: 4 });
    const client = createMockApiClient(createPeopleHandlers(db));
    const { user } = renderScreen(<EmployeeFormPage />, { client, permissions: HR, locale: 'en' });
    await fillPerson(user);
    const years = await screen.findByLabelText(/Years of experience/);
    expect(screen.getByLabelText(/Uniform size/)).toBeInTheDocument();
    expect(screen.getByLabelText(/Needs housing/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('This field is required, so it cannot be left empty.')).toBeInTheDocument();
    expect(years).toHaveAttribute('aria-invalid', 'true');
    expect(db.employees.find((one) => one.employee_code === 'E9101')).toBeUndefined();

    await user.type(years, '4');
    await user.selectOptions(screen.getByLabelText(/Uniform size/), 'opt-l');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/people\/employees\/0c/));
    expect(window.location.search).toBe('');
    const created = db.employees.find((one) => one.employee_code === 'E9101')!;
    const values = db.customFields.values.get(created.id)!;
    expect(values.get(YEARS)?.value).toEqual({ number: '4' });
    expect(values.get(SIZE)?.value).toEqual({ option_ids: ['opt-l'] });
    expect(values.has(HOUSING)).toBe(false);
  });

  it('names the required personal fields others fill; sends nothing extra when nothing was typed', async () => {
    const db = createPeopleDb({ count: 4 });
    db.customFields.fields.find((one) => one.id === HOUSING)!.required = true;
    db.customFields.fields.find((one) => one.id === YEARS)!.required = false;
    let valuesSaved = 0;
    const client = createMockApiClient([
      http.put('*/v1/people/employees/:id/custom-fields', () => {
        valuesSaved += 1;
        return undefined;
      }),
      ...createPeopleHandlers(db),
    ]);
    const { user } = renderScreen(<EmployeeFormPage />, { client, permissions: FILE_ONLY, locale: 'en' });
    await fillPerson(user);
    expect(
      await screen.findByText(
        'Required personal fields you may not fill in; a holder of the personal-data right fills them in the employee file: Needs housing',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText(/Needs housing/)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/people\/employees\/0c/));
    expect(valuesSaved).toBe(0);
  });

  it('when the values are refused after the person was created, opens his file on them and says so', async () => {
    const db = createPeopleDb({ count: 4 });
    const client = createMockApiClient([
      http.put('*/v1/people/employees/:id/custom-fields', () =>
        HttpResponse.json({ error: { code: 'INTERNAL', message: 'test', request_id: 'r', details: [] } }, { status: 500 }),
      ),
      ...createPeopleHandlers(db),
    ]);
    const { user } = renderScreen(<EmployeeFormPage />, { client, permissions: HR, locale: 'en' });
    await fillPerson(user);
    await user.type(await screen.findByLabelText(/Years of experience/), '2');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(window.location.search).toBe('?tab=fields&values=unsaved'));
    expect(db.employees.find((one) => one.employee_code === 'E9101')).toBeDefined();
  });

  it('lets the person be saved when the fields cannot be loaded, and offers to try again', async () => {
    const db = createPeopleDb({ count: 4 });
    const client = createMockApiClient([
      http.get('*/v1/people/custom-fields', () =>
        HttpResponse.json({ error: { code: 'INTERNAL', message: 'test', request_id: 'r', details: [] } }, { status: 500 }),
      ),
      ...createPeopleHandlers(db),
    ]);
    renderScreen(<EmployeeFormPage />, { client, permissions: HR });
    expect(await screen.findByText('تعذّر تحميل الحقول الإضافية. يمكنك حفظ الموظف الآن وتعبئتها من ملفه لاحقًا.', { exact: false })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'أعد المحاولة' })).toBeInTheDocument();
  });
});
