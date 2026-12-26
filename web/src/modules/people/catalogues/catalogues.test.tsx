import { addDays } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { type RequestHandler, http } from 'msw';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { BusinessUnitsPage } from './BusinessUnitsPage';
import { GradesPage } from './GradesPage';

configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);

function open(
  page: ReactElement,
  { permissions = HR, locale = 'en', prepare, extra = [] }: { permissions?: Permissions; locale?: 'ar' | 'en'; prepare?: (db: PeopleDb) => void; extra?: RequestHandler[] } = {},
) {
  const db = createPeopleDb({ count: 8 });
  prepare?.(db);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  return { db, ...renderScreen(page, { client, permissions, locale }) };
}

const cardOf = (name: string) => within(screen.getByRole('heading', { name }).closest('li')!);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('business units (T-0249 S1)', () => {
  it('lists the units with their switch, people and manager, and adds one with a manager', async () => {
    const { user, db } = open(<BusinessUnitsPage />);
    await screen.findByRole('heading', { name: 'Retail sector' });
    expect(cardOf('Retail sector').getByText('On')).toBeInTheDocument();
    expect(cardOf('Projects sector').getByText('Switched off')).toBeInTheDocument();
    expect(cardOf('Retail sector').getByText(db.employees[1]!.full_name_en)).toBeInTheDocument();
    expect(cardOf('Wholesale sector').getByText('No manager')).toBeInTheDocument();
    // Employees 0 and 4 have Retail; both are active.
    expect(cardOf('Retail sector').getByText('Employees: 2')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Add business unit' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add business unit' }));
    await user.type(dialog.getByLabelText(/^Name in Arabic/), 'قطاع الخدمات');
    await user.type(dialog.getByLabelText(/^Name in English/), 'Services sector');
    const manager = db.employees[2]!;
    await dialog.findByRole('option', { name: new RegExp(manager.employee_code) });
    await user.selectOptions(dialog.getByLabelText(/^Unit manager/), manager.id);
    await user.click(dialog.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('Business unit saved.')).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Services sector' })).toBeInTheDocument();
    expect(db.catalogues.units.at(-1)).toMatchObject({ name_ar: 'قطاع الخدمات', manager_employee_id: manager.id, active: true, code: null });
  }, 40_000);

  it('says on the field that a code is taken', async () => {
    const { user, db } = open(<BusinessUnitsPage />);
    await user.click(await screen.findByRole('button', { name: 'Edit Wholesale sector' }));
    const dialog = within(await screen.findByRole('dialog'));
    // A unit with a code opens with its code shown.
    const code = dialog.getByLabelText(/^Code/);
    await user.clear(code);
    await user.type(code, 'RET');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('Another value already has this code.')).toBeInTheDocument();
    expect(db.catalogues.units[1]!.code).toBe('WHS');
  }, 40_000);

  it('warns before switching off about the waiting changes that move people to it (q689-6)', async () => {
    const { user, db } = open(<BusinessUnitsPage />, {
      prepare: (people) => {
        const wholesale = people.catalogues.units[1]!;
        const employee = people.employees[2]!;
        people.job.changes.push({
          ...people.job.changes[0]!,
          id: '0e400000-0000-4000-8000-000000000099',
          employee: { id: employee.id, employee_code: employee.employee_code, full_name_ar: employee.full_name_ar, full_name_en: employee.full_name_en },
          effective_date: addDays(people.today, 20),
          status: 'SCHEDULED',
          changes: [{ field: 'BUSINESS_UNIT', before: null, before_name: null, after: wholesale.id, after_name: { name_ar: wholesale.name_ar, name_en: wholesale.name_en } }],
        });
      },
    });
    await user.click(await screen.findByRole('button', { name: 'Switch off Wholesale sector' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Switch off Wholesale sector?' }));
    expect(dialog.getByText(/It stays on the files of the employees who have it \(1\)/)).toBeInTheDocument();
    expect(await dialog.findByText(/Coming dated changes that move employees to it: 1\./)).toBeInTheDocument();
    expect(dialog.getByRole('link', { name: 'See the coming changes' })).toHaveAttribute('href', '/people/job-changes');
    await user.click(dialog.getByRole('button', { name: 'Switch off' }));
    expect(await screen.findByText('Switched off. It stays on the files that have it.')).toBeInTheDocument();
    expect(db.catalogues.units[1]!.active).toBe(false);
    expect(await cardOf('Wholesale sector').findByText('Switched off')).toBeInTheDocument();
  }, 40_000);

  it('says when nothing waits, and switches a value on again', async () => {
    const { user, db } = open(<BusinessUnitsPage />);
    await user.click(await screen.findByRole('button', { name: 'Switch off Retail sector' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText('No coming dated change moves an employee to it.')).toBeInTheDocument();
    // The dialog also has a corner close button with the same name; the first one is the footer button.
    await user.click(dialog.getAllByRole('button', { name: 'Cancel' })[0]!);

    await user.click(screen.getByRole('button', { name: 'Switch on Projects sector' }));
    const on = within(await screen.findByRole('dialog', { name: 'Switch on Projects sector?' }));
    await user.click(on.getByRole('button', { name: 'Switch on' }));
    expect(await screen.findByText('Switched on.')).toBeInTheDocument();
    expect(db.catalogues.units[2]!.active).toBe(true);
  }, 40_000);

  it('refuses to delete a unit in use and offers to switch it off; deletes one nobody has', async () => {
    const { user, db } = open(<BusinessUnitsPage />);
    await user.click(await screen.findByRole('button', { name: 'Delete Retail sector' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Delete Retail sector?' }));
    await user.click(dialog.getByRole('button', { name: 'Yes, delete it' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('It cannot be deleted: employee files or dated changes, also past ones, name it.');
    expect(db.catalogues.units).toHaveLength(3);
    await user.click(dialog.getByRole('button', { name: 'Switch it off instead' }));
    expect(await screen.findByRole('dialog', { name: 'Switch off Retail sector?' })).toBeInTheDocument();
    await user.click(within(screen.getByRole('dialog')).getAllByRole('button', { name: 'Cancel' })[0]!);

    // Nobody has Wholesale once its only holder has left the catalogue.
    db.employees = db.employees.map((employee) => (employee.business_unit_id === db.catalogues.units[1]!.id ? { ...employee, business_unit_id: null } : employee));
    await user.click(screen.getByRole('button', { name: 'Delete Wholesale sector' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, delete it' }));
    expect(await screen.findByText('Deleted.')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'Wholesale sector' })).not.toBeInTheDocument());
    expect(db.catalogues.units.map((unit) => unit.name_en)).toEqual(['Retail sector', 'Projects sector']);
  }, 40_000);

  it('shows a reader the units without any action', async () => {
    open(<BusinessUnitsPage />, { permissions: READER });
    expect(await screen.findByRole('heading', { name: 'Retail sector' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add business unit|^Edit|^Switch|^Delete/ })).not.toBeInTheDocument();
    expect(screen.queryByText(/You see only the employees in your reach/)).not.toBeInTheDocument();
  });

  it('tells a reader of only some employees that counts and managers cover only them, and offers no change', async () => {
    open(<BusinessUnitsPage />, { prepare: (db) => (db.list.limited = true) });
    expect(await screen.findByText(/You see only the employees in your reach/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add business unit|^Edit|^Switch|^Delete/ })).not.toBeInTheDocument();
  });

  it('starts an empty catalogue from its empty state', async () => {
    const { user } = open(<BusinessUnitsPage />, { prepare: (db) => (db.catalogues.units = []) });
    expect(await screen.findByText('No business units yet')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Add business unit' }));
    expect(await screen.findByRole('dialog', { name: 'Add business unit' })).toBeInTheDocument();
  });
});

describe('grades (T-0249 S1)', () => {
  it('shows the ladder in its order in Arabic and adds a grade at the bottom', async () => {
    const { user, db } = open(<GradesPage />, { locale: 'ar' });
    const list = within(await screen.findByRole('list', { name: 'الدرجات الوظيفية' }));
    expect(list.getAllByRole('heading').map((heading) => heading.textContent)).toEqual(['الدرجة الأولى', 'الدرجة الثانية', 'الدرجة الثالثة', 'درجة متدرب']);
    expect(cardOf('درجة متدرب').getByText('موقوفة')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'إضافة درجة' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'إضافة درجة' }));
    const order = dialog.getByLabelText(/^الترتيب في السلّم/);
    expect(order).toHaveValue('11');
    await user.type(dialog.getByLabelText(/^الاسم بالعربية/), 'الدرجة الرابعة');
    await user.type(dialog.getByLabelText(/^الاسم بالإنجليزية/), 'Grade 4');
    await user.clear(order);
    await user.type(order, '0');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText('اكتب رقمًا من 1 إلى 999.')).toBeInTheDocument();
    await user.clear(order);
    await user.type(order, '٤');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت الدرجة.')).toBeInTheDocument();
    expect(db.catalogues.grades.at(-1)).toMatchObject({ name_en: 'Grade 4', sort_order: 4, active: true });
    // The list is drawn again after the save, so it is looked up again.
    await waitFor(() =>
      expect(within(screen.getByRole('list', { name: 'الدرجات الوظيفية' })).getAllByRole('heading').map((heading) => heading.textContent)).toContain('الدرجة الرابعة'),
    );
  }, 40_000);

  it('shows the denied state when the list may not be read', async () => {
    open(<GradesPage />, { extra: [http.get('*/v1/people/grades', () => errorBody(403, 'FORBIDDEN'))] });
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });

  it('refuses to delete a switched-off grade in a dated change, also a past one, without offering to switch it off', async () => {
    const { user, db } = open(<GradesPage />, {
      prepare: (people) => {
        const grade = people.catalogues.grades[2]!;
        grade.active = false;
        people.employees = people.employees.map((employee) => (employee.grade_id === grade.id ? { ...employee, grade_id: null } : employee));
        people.job.changes.push({
          ...people.job.changes[0]!,
          id: '0e400000-0000-4000-8000-000000000098',
          employee: { id: employeeId(5), employee_code: 'E1006', full_name_ar: 'م', full_name_en: 'M' },
          status: 'CANCELLED',
          changes: [{ field: 'GRADE', before: null, before_name: null, after: grade.id, after_name: null }],
        });
      },
    });
    await user.click(await screen.findByRole('button', { name: 'Delete Grade 3' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Yes, delete it' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('It cannot be deleted');
    expect(dialog.getByRole('alert')).toHaveTextContent('It is already switched off');
    expect(dialog.queryByRole('button', { name: 'Switch it off instead' })).not.toBeInTheDocument();
    expect(db.catalogues.grades).toHaveLength(4);
  }, 40_000);
});
