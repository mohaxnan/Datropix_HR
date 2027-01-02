import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createDisciplineDb, createDisciplineHandlers } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { categoryRefusal } from './categories';
import type { ViolationSeverityLevel } from './disciplineTypes';
import { movedPlaces, rankOf } from './severities';
import { ViolationsPage } from './ViolationsPages';
import { ViolationTypesPage } from './ViolationTypesPage';

vi.setConfig({ testTimeout: 25_000 });

const ADMIN = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord, PERMISSION.disciplineRuleManage]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead]);

const level = (code: string, position: number): ViolationSeverityLevel => ({ code, name_ar: code, name_en: code, position, active: true });

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people });
  return { db, people, client: createMockApiClient([...extra, ...createPeopleHandlers(people), ...createDisciplineHandlers(db)]) };
}

beforeEach(() => window.history.replaceState(null, '', '/discipline/table?view=severities'));

describe('the order of the severities', () => {
  const three = [level('LOW', 10), level('MEDIUM', 20), level('HIGH', 30)];
  const written = (items: ViolationSeverityLevel[], index: number, by: -1 | 1) => movedPlaces(items, index, by).map(({ item, position }) => [item.code, position]);

  it('moves one between its new neighbours, and numbers all again when there is no room', () => {
    expect(written(three, 0, 1)).toEqual([['LOW', 25]]);
    expect(written(three, 1, 1)).toEqual([['MEDIUM', 40]]);
    expect(written(three, 1, -1)).toEqual([['MEDIUM', 4]]);
    expect(written(three, 0, -1)).toEqual([]);
    expect(written([level('A', 0), level('B', 1), level('C', 2)], 2, -1)).toEqual([['A', 10], ['C', 20], ['B', 30]]);
  });

  it('gives the first, the last and the others their look', () => {
    expect(three.map(({ code }) => rankOf(three, code))).toEqual(['lowest', 'middle', 'highest']);
    expect(rankOf([level('ONE', 1)], 'ONE')).toBe('middle');
    expect(rankOf(three, 'GONE')).toBeNull();
  });
});

it('a name that is used already is said at its field, for categories and severities', () => {
  const failure = { details: [{ field: 'name_ar', code: 'DUPLICATE' }, { field: 'name_en', code: 'TOO_LONG' }] } as unknown as Parameters<typeof categoryRefusal>[0];
  expect(categoryRefusal(failure)).toEqual({ name_ar: 'categories.duplicate', name_en: 'form.invalid' });
});

describe('the page of the severities', () => {
  const names = () => within(screen.getByRole('list', { name: 'Severities' })).getAllByRole('listitem').map((item) => item.textContent?.replace(/Off|Rename/g, '').trim());

  it('adds, names again, moves and switches off; nothing can be deleted', async () => {
    const { db, client } = setup();
    const { user } = renderScreen(<ViolationTypesPage />, { client, permissions: ADMIN, locale: 'en' });
    await screen.findByRole('list', { name: 'Severities' });
    expect(names()).toEqual(['Low', 'Medium', 'High']);
    expect(screen.queryByRole('button', { name: /Delete/ })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Add a severity' }));
    let dialog = await screen.findByRole('dialog', { name: 'New severity' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(2);
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'جسيمة');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Grave');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(names()).toEqual(['Low', 'Medium', 'High', 'Grave']));

    await user.click(screen.getByRole('button', { name: 'Rename Low' }));
    dialog = await screen.findByRole('dialog', { name: 'Rename the severity' });
    await user.clear(within(dialog).getByLabelText(/^Name in English/));
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Minor');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(names()[0]).toBe('Minor'));
    expect(db.severities[0]).toMatchObject({ code: 'LOW', name_en: 'Minor', position: 10, active: true });

    await user.click(screen.getByRole('button', { name: 'Move “Minor” down' }));
    await waitFor(() => expect(names()).toEqual(['Medium', 'Minor', 'High', 'Grave']));
    await user.click(screen.getByRole('switch', { name: 'Switch on “Grave”' }));
    expect(await screen.findByText(/“Grave” was switched off/)).toBeInTheDocument();
    expect(db.severities.find(({ name_en }) => name_en === 'Grave')?.active).toBe(false);
  });

  it('is only read without the right to change the rules, and says when it may not be read', async () => {
    const { client } = setup();
    const { unmount } = renderScreen(<ViolationTypesPage />, { client, permissions: READER, locale: 'en' });
    await screen.findByRole('list', { name: 'Severities' });
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Add a severity' })).toBeNull();
    unmount();
    const denied = setup([http.get('*/v1/discipline/severities', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))]);
    renderScreen(<ViolationTypesPage />, { client: denied.client, permissions: READER, locale: 'en' });
    await waitFor(() => expect(document.querySelector('.lucide-lock')).not.toBeNull());
    expect(screen.queryByRole('list', { name: 'Severities' })).toBeNull();
  });
});

describe('recording by a rule that asks for no words', () => {
  it('offers the severities in use, and lets the reason be empty', async () => {
    window.history.replaceState(null, '', '/discipline/violations');
    const { db, people, client } = setup();
    db.severities[1]!.active = false;
    db.types[0]!.reason_required = false;
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: ADMIN, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record a violation' }));
    const dialog = await screen.findByRole('dialog', { name: 'Record a violation' });
    const employee = dialog.querySelector<HTMLSelectElement>('select[name="employee_id"]')!;
    await waitFor(() => expect(employee.options.length).toBeGreaterThan(2));
    await user.selectOptions(employee, people.employees[2]!.id);
    const rule = dialog.querySelector<HTMLSelectElement>('select[name="violation_code"]')!;
    await waitFor(() => expect(rule.options.length).toBeGreaterThan(2));
    await user.selectOptions(rule, 'late_up_to_15_min');
    expect(within(within(dialog).getByLabelText('Severity')).getAllByRole('option').map((option) => option.textContent)).toEqual(['Not stated', 'Low', 'High']);
    expect(within(dialog).getByText(/Optional for this violation/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Record the violation' }));
    await user.click(within(dialog).getByRole('button', { name: 'Confirm' }));
    await waitFor(() => expect(db.violations).toHaveLength(4));
    expect(db.violations[3]!.investigation_notes).toBeNull();
  });
});
