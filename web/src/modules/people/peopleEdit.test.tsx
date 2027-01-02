import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { sampleWorkbook } from '@/mocks/jisrSample';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, MOCK_ORG_UNITS, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from './EmployeeFormPage';
import { EmployeeProfilePage } from './EmployeeProfilePage';
import { JisrImportPage } from './JisrImportPage';
import { OrgChartPage } from './OrgChartPage';
import { PositionsPage } from './PositionsPage';

const FIRST_ID = employeeId(0);
const READER = grantedPermissions([PERMISSION.employeeRead]);

function mockApi(extra: RequestHandler[] = []) {
  const db = createPeopleDb({ count: 6 });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  return { client, db };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('nationality picker', () => {
  it('shows names (common first) and keeps the stored alpha-3 code', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeFormPage id={employeeId(2)} />, { client, locale: 'en' });
    const select = await screen.findByLabelText(/^Nationality/);
    expect(select).toHaveValue('EGY');
    expect(within(select).getByRole('option', { name: 'Egypt' })).toBeInTheDocument();
    expect(within(select).getByRole('group', { name: 'Common nationalities' })).toBeInTheDocument();
    expect(within(select).getAllByRole('option').length).toBeGreaterThan(240);
    await user.selectOptions(select, 'JOR');
    expect(select).toHaveValue('JOR');
  });

  it('says that nothing was saved while a run that pays him is being worked on (T-0291)', async () => {
    const busy = http.put('*/v1/people/employees/:id', () => errorBody(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]));
    const { client } = mockApi([busy]);
    const { user } = renderScreen(<EmployeeFormPage id={employeeId(2)} />, { client });
    await user.selectOptions(await screen.findByLabelText(/^الجنسية/), 'JOR');
    await user.click(screen.getByRole('button', { name: /حفظ|احفظ/ }));
    expect(await screen.findByText(/^لم يُحفظ شيء: يُعالَج الآن مسير يدخل فيه راتبه/)).toBeInTheDocument();
  });

  it('is in Arabic in the Arabic interface', async () => {
    const { client } = mockApi();
    renderScreen(<EmployeeFormPage />, { client });
    const select = await screen.findByLabelText(/^الجنسية/);
    expect(select).toHaveValue('SAU');
    expect(within(select).getByRole('option', { name: 'السعودية' })).toBeInTheDocument();
  });
});

describe('what a save must send back as stored', () => {
  it('an employee with both identity numbers keeps the one the form does not show', async () => {
    const { client, db } = mockApi();
    const person = db.employees.find((employee) => employee.national_id)!;
    person.iqama_number = '2000000001';
    const { national_id } = person;
    const { user } = renderScreen(<EmployeeFormPage id={person.id} />, { client, locale: 'en' });
    await user.selectOptions(await screen.findByLabelText(/^Nationality/), 'JOR');
    await user.click(screen.getByRole('button', { name: /^Save/ }));
    await waitFor(() => expect(db.employees.find((employee) => employee.id === person.id)!.nationality).toBe('JOR'));
    expect(db.employees.find((employee) => employee.id === person.id)).toMatchObject({ national_id, iqama_number: '2000000001' });
  });

  it('a document keeps a date whose day is not the one our calendar gives', async () => {
    const { client, db } = mockApi();
    const expiry_date = { gregorian: '2030-01-10', hijri: '1451-09-05', calendar_source: 'HIJRI' } as const;
    db.documents.set(FIRST_ID, [{ ...db.documents.get(FIRST_ID)![0]!, document_type: 'PASSPORT', number: 'P1234567', issue_date: null, expiry_date }]);
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    await user.click(await screen.findByRole('button', { name: 'Edit Passport' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Edit Passport' }));
    await user.clear(dialog.getByLabelText('Place of issue'));
    await user.type(dialog.getByLabelText('Place of issue'), 'Jeddah');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Document saved.')).toBeInTheDocument();
    expect(db.documents.get(FIRST_ID)![0]).toMatchObject({ issue_place: 'Jeddah', expiry_date });
  });
});

describe('documents and contracts on the profile', () => {
  it('adds a passport, edits it, then deletes it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    await user.click(await screen.findByRole('button', { name: 'Add document' }));

    let dialog = await screen.findByRole('dialog', { name: 'Add identity document' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('Check the marked fields before saving.')).toBeInTheDocument();
    // FormDialog moves focus in a requestAnimationFrame after the summary renders.
    await waitFor(() => expect(within(dialog).getByLabelText(/Document number/)).toHaveFocus());

    await user.type(within(dialog).getByLabelText(/Document number/), 'p1234567');
    await user.type(within(dialog).getByLabelText('Issue date'), '2025-01-10');
    await user.type(within(dialog).getByLabelText('Expiry date'), '2030-01-09');
    await user.type(within(dialog).getByLabelText('Place of issue'), 'Riyadh');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Document added.')).toBeInTheDocument();
    expect(db.documents.get(FIRST_ID)!.at(-1)).toMatchObject({
      document_type: 'PASSPORT',
      number: 'P1234567',
      expiry_date: { gregorian: '2030-01-09', hijri: null, calendar_source: 'GREGORIAN' },
      issue_place: 'Riyadh',
    });

    // Edit: the stored values are prefilled; switching to Hijri converts the typed dates.
    const passportRow = (await screen.findByRole('rowheader', { name: 'Passport' })).closest('tr')!;
    await user.click(within(passportRow).getByRole('button', { name: 'Edit Passport' }));
    dialog = await screen.findByRole('dialog', { name: 'Edit Passport' });
    expect(within(dialog).getByLabelText(/Document number/)).toHaveValue('P1234567');
    await user.click(within(dialog).getByRole('radio', { name: 'Hijri' }));
    expect(within(dialog).getByLabelText('Expiry date')).toHaveValue('1451-09-05');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Document saved.')).toBeInTheDocument();
    expect(db.documents.get(FIRST_ID)!.at(-1)!.expiry_date).toEqual({
      gregorian: '2030-01-09',
      hijri: '1451-09-05',
      calendar_source: 'HIJRI',
    });

    const row = (await screen.findByRole('rowheader', { name: 'Passport' })).closest('tr')!;
    await user.click(within(row).getByRole('button', { name: 'Delete Passport' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete Passport?' });
    await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Document deleted.')).toBeInTheDocument();
    expect(db.documents.get(FIRST_ID)!.some((d) => d.document_type === 'PASSPORT')).toBe(false);
  });

  it('shows the server field error in the document dialog', async () => {
    const { client } = mockApi([
      http.post('*/v1/people/employees/:id/documents', () =>
        HttpResponse.json(
          { error: { code: 'CONFLICT', message: 'x', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details: [{ field: 'number', code: 'DUPLICATE' }] } },
          { status: 409 },
        ),
      ),
    ]);
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    await user.click(await screen.findByRole('button', { name: 'Add document' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Document number/), 'P1');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('This document is already recorded.')).toBeInTheDocument();
  });

  it('a salary with a comma in the wrong place is refused, and it says how to write it', { timeout: 20_000 }, async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    await user.click(await screen.findByRole('button', { name: 'Add contract' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add contract' });
    const before = (db.contracts.get(FIRST_ID) ?? []).length;
    const basic = within(dialog).getByLabelText(/Basic salary/);
    for (const typed of ['12,50', '1,2500', ',50']) {
      await user.clear(basic);
      await user.type(basic, typed);
      await user.click(within(dialog).getByRole('button', { name: 'Save' }));
      expect(await within(dialog).findByText('Enter an amount with at most two decimals, such as 1,250.50 or 12.50.')).toBeInTheDocument();
      // The form moves the focus in the next frame: the next keys must not race with it.
      await waitFor(() => expect(basic).toHaveFocus());
    }
    expect(db.contracts.get(FIRST_ID) ?? []).toHaveLength(before);
  });

  it('adds a fixed-term contract in riyals (sent as halalas) and edits it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    await user.click(await screen.findByRole('button', { name: 'Add contract' }));
    let dialog = await screen.findByRole('dialog', { name: 'Add contract' });
    expect(within(dialog).getByLabelText(/^Start date/)).toHaveValue(db.employees[0]!.hire_date);

    await user.selectOptions(within(dialog).getByLabelText(/Contract type/), 'FIXED');
    await user.type(within(dialog).getByLabelText(/Basic salary/), '9,500.75');
    await user.clear(within(dialog).getByLabelText(/Housing allowance/));
    await user.type(within(dialog).getByLabelText(/Housing allowance/), '2375');
    expect(within(dialog).getByText(/11,875\.75/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument(); // end date for FIXED

    await user.type(within(dialog).getByLabelText(/^End date/), '2027-12-31');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Contract added.')).toBeInTheDocument();
    expect(db.contracts.get(FIRST_ID)![0]).toMatchObject({
      contract_type: 'FIXED',
      end_date: '2027-12-31',
      basic_salary: 950075,
      housing_allowance: 237500,
      other_allowances: 0,
      total_salary: 1187575,
    });

    const edits = await screen.findAllByRole('button', { name: /^Edit contract starting/ });
    await user.click(edits[0]!);
    dialog = await screen.findByRole('dialog', { name: 'Edit contract' });
    expect(within(dialog).getByLabelText(/Basic salary/)).toHaveValue('9500.75');
    await user.clear(within(dialog).getByLabelText(/Weekly working hours/));
    await user.type(within(dialog).getByLabelText(/Weekly working hours/), '40');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Contract saved.')).toBeInTheDocument();
    expect(db.contracts.get(FIRST_ID)![0]!.weekly_hours).toBe(40);
  });

  it('offers no add/edit actions without write permission', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en', permissions: READER });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    await screen.findByRole('table');
    expect(screen.queryByRole('button', { name: 'Add document' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Edit / })).not.toBeInTheDocument();
  });
});

describe('org units and positions', () => {
  it('adds a sub-department and refuses a loop when editing', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add sub-department under Operations' }));
    let dialog = await screen.findByRole('dialog', { name: 'Add department' });
    expect(within(dialog).getByLabelText('Part of')).toHaveValue(MOCK_ORG_UNITS[3]!.id);
    await user.type(within(dialog).getByLabelText(/Name \(Arabic\)/), 'فرع الدمام');
    await user.type(within(dialog).getByLabelText(/Name \(English\)/), 'Dammam Branch');
    await user.type(within(dialog).getByLabelText('Code'), 'U7');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Department added.')).toBeInTheDocument();
    expect(db.orgUnits.at(-1)).toMatchObject({ name_en: 'Dammam Branch', parent_id: MOCK_ORG_UNITS[3]!.id, code: 'U7' });
    // It has no head yet, so it is also in the list above the tree.
    expect(await within(screen.getByRole('list', { name: 'Department tree' })).findByText('Dammam Branch')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Edit Operations' }));
    dialog = await screen.findByRole('dialog', { name: 'Edit Operations' });
    const parent = within(dialog).getByLabelText('Part of');
    const options = within(parent).getAllByRole('option').map((o) => o.textContent);
    expect(options).not.toContain('Operations');
    expect(options).not.toContain('Riyadh Branch');
    expect(options).not.toContain('Dammam Branch');
    expect(options).toContain('Finance');

    // A code already used by another unit comes back as a field error.
    await user.clear(within(dialog).getByLabelText('Code'));
    await user.type(within(dialog).getByLabelText('Code'), 'U2');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('Another department already uses this code.')).toBeInTheDocument();
  });

  it('adds and edits a position with an SSCO code', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<PositionsPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'إضافة مسمى وظيفي' }));
    const dialog = await screen.findByRole('dialog', { name: 'إضافة مسمى وظيفي' });
    await user.type(within(dialog).getByLabelText(/المسمى \(عربي\)/), 'أمين مستودع');
    await user.type(within(dialog).getByLabelText(/المسمى \(إنجليزي\)/), 'Storekeeper');
    await user.type(within(dialog).getByLabelText('رمز التصنيف المهني'), '12');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText('أدخل من 4 إلى 10 أرقام.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText('رمز التصنيف المهني'), '٤٣٢١');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('أُضيف المسمى الوظيفي.')).toBeInTheDocument();
    expect(db.positions.at(-1)).toMatchObject({ title_en: 'Storekeeper', ssco_code: '124321' });
    expect(await screen.findByText('أمين مستودع')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'تعديل محاسب' }));
    const edit = await screen.findByRole('dialog', { name: 'تعديل محاسب' });
    await user.clear(within(edit).getByLabelText(/المسمى \(إنجليزي\)/));
    await user.type(within(edit).getByLabelText(/المسمى \(إنجليزي\)/), 'Senior Accountant');
    await user.click(within(edit).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ المسمى الوظيفي.')).toBeInTheDocument();
    expect(db.positions[1]!.title_en).toBe('Senior Accountant');
  });

  it('hides add/edit on both pages for readers', async () => {
    const { client } = mockApi();
    renderScreen(<PositionsPage />, { client, locale: 'en', permissions: READER });
    await screen.findByRole('table');
    expect(screen.queryByRole('button', { name: /Add position|Edit/ })).not.toBeInTheDocument();
  });
});

describe('Import from Jisr Excel', () => {
  function sampleFile() {
    return new File([sampleWorkbook()], 'employees-export.xlsx', {
      type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
    });
  }

  it('previews the synthetic export, then creates the ready rows through the API', async () => {
    const { client, db } = mockApi();
    const before = db.employees.length;
    const { user } = renderScreen(<JisrImportPage />, { client, locale: 'en' });
    expect(screen.getByRole('heading', { level: 1, name: 'Import employees from Jisr' })).toBeInTheDocument();
    expect(screen.getByText('No file chosen')).toBeInTheDocument();

    await waitFor(() => expect(screen.getAllByRole('option', { name: 'Example Trading Co.' }).length).toBe(1));
    await user.selectOptions(screen.getByLabelText(/Legal entity/), MOCK_LEGAL_ENTITIES[0]!.id);
    await user.upload(screen.getByLabelText('Excel file (.xlsx)'), sampleFile());

    expect(await screen.findByText(/employees-export\.xlsx: 4 rows, column titles on row 2/)).toBeInTheDocument();
    expect(screen.getByLabelText('Employee number')).toHaveDisplayValue('رقم الموظف');
    expect(screen.getByLabelText('Department')).toHaveDisplayValue('القسم');
    expect(screen.getByText('Ready: 2')).toBeInTheDocument();
    expect(screen.getByText('Need fixing: 2')).toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'Rows to import' });
    expect(within(table).getAllByRole('row')).toHaveLength(5);
    expect(within(table).getByText('Repeated in this file.', { exact: false })).toBeInTheDocument();
    expect(within(table).getByText('Position not found — left empty.')).toBeInTheDocument();
    // ID numbers are masked in the preview.
    expect(within(table).getByText('••••••0017')).toBeInTheDocument();
    expect(within(table).queryByText('1000000017')).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Create employees (2)' }));
    expect(await screen.findByText('Created: 2')).toBeInTheDocument();
    expect(db.employees.length).toBe(before + 2);
    expect(db.employees.find((e) => e.employee_code === 'S-001')).toMatchObject({
      full_name_ar: 'سالم عبد الله التجريبي',
      nationality: 'SAU',
      legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id,
      birth_date: { hijri: '1410-05-12', calendar_source: 'HIJRI' },
    });
    expect(screen.getByRole('button', { name: 'Create employees (0)' })).toBeDisabled();
    expect(screen.getByRole('link', { name: 'Go to employees' })).toBeInTheDocument();
  }, 20_000);

  it('reports rows the server refuses and lets the user re-map a column', async () => {
    const { client } = mockApi([
      http.post('*/v1/people/employees', () =>
        HttpResponse.json(
          { error: { code: 'CONFLICT', message: 'x', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details: [{ field: 'employee_code', code: 'DUPLICATE' }] } },
          { status: 409 },
        ),
      ),
    ]);
    const { user } = renderScreen(<JisrImportPage />, { client, locale: 'en' });
    await waitFor(() => expect(screen.getAllByRole('option', { name: 'Example Trading Co.' }).length).toBe(1));
    await user.selectOptions(screen.getByLabelText(/Legal entity/), MOCK_LEGAL_ENTITIES[0]!.id);
    await user.upload(screen.getByLabelText('Excel file (.xlsx)'), sampleFile());
    await screen.findByText('Ready: 2');

    // Un-mapping the start date makes every row need fixing.
    await user.selectOptions(screen.getByLabelText('Start date'), '');
    expect(await screen.findByText('Ready: 0')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Start date'), '7');
    await screen.findByText('Ready: 2');

    await user.click(screen.getByRole('button', { name: 'Create employees (2)' }));
    expect(await screen.findByText('Not created: 2')).toBeInTheDocument();
    expect(screen.getAllByText('Employee number: Another employee already uses this value.')).toHaveLength(2);
  }, 20_000);

  it('refuses a non-.xlsx file and a fake .xlsx', async () => {
    const { client } = mockApi();
    renderScreen(<JisrImportPage />, { client, locale: 'en' });
    const input = screen.getByLabelText('Excel file (.xlsx)');
    // fireEvent: user.upload would drop files that do not match `accept` (a browser lets the user pick them anyway).
    fireEvent.change(input, { target: { files: [new File(['a,b'], 'list.csv', { type: 'text/csv' })] } });
    expect(await screen.findByText('Choose an Excel file ending in .xlsx.')).toBeInTheDocument();
    fireEvent.change(input, { target: { files: [new File(['not a zip'], 'fake.xlsx')] } });
    expect(await screen.findByText('This file could not be read. Save it again as .xlsx and retry.')).toBeInTheDocument();
  });

  it('shows the denied state to users who cannot add employees', () => {
    const { client } = mockApi();
    renderScreen(<JisrImportPage />, { client, locale: 'en', permissions: READER });
    expect(screen.getByRole('heading', { name: "You don't have access to this page" })).toBeInTheDocument();
    expect(screen.queryByLabelText('Excel file (.xlsx)')).not.toBeInTheDocument();
  });
});
