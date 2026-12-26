import { configure, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from '../EmployeeFormPage';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { codes, heads, openList, recorder } from '../list/listTestKit';

// T-0249 S1: the business unit and the grade on the employee's file, in his dated changes and in the list.
configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);

function open(page: ReactElement, prepare?: (db: PeopleDb) => void) {
  const db = createPeopleDb({ count: 8 });
  prepare?.(db);
  const sent: unknown[] = [];
  const spy = http.post('*/v1/people/employees/:id/employment-changes', async ({ request }) => {
    sent.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(db)]);
  return { db, sent, ...renderScreen(page, { client, permissions: HR, locale: 'en' }) };
}
const atJob = (id: string) => {
  window.history.replaceState(null, '', `/people/employees/${id}?tab=job`);
  return <EmployeeProfilePage id={id} />;
};
const optionsOf = (select: HTMLElement) => within(select).getAllByRole('option').map((option) => option.textContent);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
});

describe('the employee file and his dated changes', () => {
  it('shows both values, offers only switched-on ones besides his own, and moves his grade', async () => {
    // Employee 3 has the switched-off unit and the switched-off grade.
    const id = employeeId(3);
    const { user, db, sent } = open(atJob(id));
    const button = await screen.findByRole('button', { name: 'Move or change' });
    expect(await screen.findByText('Projects sector')).toBeInTheDocument();
    expect(await screen.findByText('Trainee grade')).toBeInTheDocument();

    await user.click(button);
    const dialog = within(await screen.findByRole('dialog'));
    const unit = await dialog.findByLabelText(/^Business unit/);
    expect(optionsOf(unit)).toEqual(['None', 'Retail sector', 'Wholesale sector', 'Projects sector (switched off)']);
    const grade = dialog.getByLabelText(/^Grade/);
    expect(optionsOf(grade)).toEqual(['None', 'Grade 1', 'Grade 2', 'Grade 3', 'Trainee grade (switched off)']);

    await user.selectOptions(grade, db.catalogues.grades[1]!.id);
    expect(dialog.getByText('Now: Trainee grade')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Reason/), 'Promotion');
    await user.click(dialog.getByRole('button', { name: 'Make the change' }));
    expect(await screen.findByText('The change is done.')).toBeInTheDocument();
    expect(sent.at(-1)).toMatchObject({ changes: [{ field: 'GRADE', value: db.catalogues.grades[1]!.id }] });
    expect(db.employees[3]!.grade_id).toBe(db.catalogues.grades[1]!.id);
    expect(await screen.findByText('Grade 2', { selector: 'dd' })).toBeInTheDocument();
  }, 40_000);

  it('says on the field that a value was switched off meanwhile (VALUE_INACTIVE)', async () => {
    const id = employeeId(4);
    const { user, db } = open(atJob(id));
    await user.click(await screen.findByRole('button', { name: 'Move or change' }));
    const dialog = within(await screen.findByRole('dialog'));
    const unit = await dialog.findByLabelText(/^Business unit/);
    await dialog.findByRole('option', { name: 'Wholesale sector' });
    await user.selectOptions(unit, db.catalogues.units[1]!.id);
    await user.type(dialog.getByLabelText(/^Reason/), 'New sector');
    db.catalogues.units[1]!.active = false;
    await user.click(dialog.getByRole('button', { name: 'Make the change' }));
    expect(await dialog.findByText(/The chosen business unit or grade is switched off, so nobody is moved to it\./)).toBeInTheDocument();
    expect(db.employees[4]!.business_unit_id).toBe(db.catalogues.units[0]!.id);
  }, 40_000);

  it('gives a new employee only switched-on values', async () => {
    const { db } = open(<EmployeeFormPage />);
    const unit = await screen.findByLabelText(/^Business unit/);
    await waitFor(() => expect(optionsOf(unit)).toEqual(['None', 'Retail sector', 'Wholesale sector']));
    const grade = screen.getByLabelText(/^Grade/);
    await waitFor(() => expect(optionsOf(grade)).toEqual(['None', 'Grade 1', 'Grade 2', 'Grade 3']));
    expect(db.catalogues.units).toHaveLength(3);
  });
});

describe('the employee list', () => {
  it('shows the two columns, filters by each, and sorts by the ladder', async () => {
    const asked = recorder();
    const { user, db } = await openList({ extra: asked.handlers, count: 8 });
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('checkbox', { name: 'وحدة العمل' }));
    await user.click(screen.getByRole('checkbox', { name: 'الدرجة الوظيفية' }));
    await waitFor(() => expect(heads()).toEqual(expect.arrayContaining(['وحدة العمل', 'الدرجة الوظيفية'])));
    expect(within(screen.getByRole('table')).getAllByText('قطاع التجزئة').length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));

    await user.click(screen.getByRole('button', { name: 'فرز حسب الدرجة الوظيفية' }));
    await waitFor(() => expect(asked.lists.at(-1)!.get('sort')).toBe('GRADE'));
    // Ladder order: grade 1 (E1001, E1006), grade 2 (E1002, E1007), grade 3 (E1003, E1008), trainee (E1004), none last.
    await waitFor(() => expect(codes()).toEqual(['E1001', 'E1006', 'E1002', 'E1007', 'E1003', 'E1008', 'E1004', 'E1005']));

    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    const filter = await screen.findByRole('combobox', { name: 'وحدة العمل' });
    await within(filter).findByRole('option', { name: 'قطاع المشاريع (موقوفة)' });
    await user.selectOptions(filter, db.catalogues.units[0]!.id);
    await waitFor(() => expect(asked.lists.at(-1)!.get('business_unit_id')).toBe(db.catalogues.units[0]!.id));
    await waitFor(() => expect(codes()).toEqual(['E1001', 'E1005']));
    expect(await screen.findByRole('button', { name: 'إزالة تصفية «وحدة العمل»' })).toBeInTheDocument();
  }, 60_000);
});
