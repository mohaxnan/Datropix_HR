import { configure, screen, waitFor, within } from '@testing-library/react';
import { type RequestHandler, http } from 'msw';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { WorkLocationsPage } from '../job/WorkLocationsPage';
import { codes, heads, openList, recorder } from '../list/listTestKit';
import { AreasPage } from './AreasPage';

// T-0249 S2: the areas page, the area and time zone of a work location, and the list's area column and filter.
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
const optionsOf = (select: HTMLElement) => within(select).getAllByRole('option').map((option) => option.textContent);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
});

describe('areas (T-0249 S2)', () => {
  it('lists the areas with country, places and manager, and adds one in another country', async () => {
    const { user, db } = open(<AreasPage />);
    await screen.findByRole('heading', { name: 'Central region' });
    expect(cardOf('Central region').getByText('Saudi Arabia')).toBeInTheDocument();
    expect(cardOf('Central region').getByText('Work locations: 1')).toBeInTheDocument();
    expect(cardOf('Central region').getByText(db.employees[2]!.full_name_en)).toBeInTheDocument();
    expect(cardOf('Emirates region').getByText('United Arab Emirates')).toBeInTheDocument();
    expect(cardOf('Emirates region').getByText('No manager')).toBeInTheDocument();
    expect(cardOf('Northern region').getByText('Switched off')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Work locations' })).toHaveAttribute('href', '/people/work-locations');

    await user.click(screen.getByRole('button', { name: 'Add area' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add area' }));
    const country = dialog.getByLabelText(/^Country/);
    expect(country).toHaveValue('SAU');
    await user.type(dialog.getByLabelText(/^Name in Arabic/), 'منطقة الكويت');
    await user.type(dialog.getByLabelText(/^Name in English/), 'Kuwait region');
    await user.selectOptions(country, 'KWT');
    await user.click(dialog.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('Area saved.')).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Kuwait region' })).toBeInTheDocument();
    expect(db.catalogues.areas.at(-1)).toMatchObject({ name_ar: 'منطقة الكويت', country: 'KWT', manager_employee_id: null, active: true, code: null });
  }, 40_000);

  it('says on the field in Arabic when the server does not know the country', async () => {
    const { user } = open(<AreasPage />, {
      locale: 'ar',
      extra: [http.post('*/v1/people/areas', () => errorBody(400, 'VALIDATION_FAILED', [{ field: 'country', code: 'INVALID_VALUE' }]))],
    });
    expect(await screen.findByRole('list', { name: 'المناطق' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إضافة منطقة' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'إضافة منطقة' }));
    await user.type(dialog.getByLabelText(/^الاسم بالعربية/), 'منطقة');
    await user.type(dialog.getByLabelText(/^الاسم بالإنجليزية/), 'Region');
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText('اختر دولة من القائمة.')).toBeInTheDocument();
  }, 40_000);

  it('refuses to delete an area with places and switches it off instead, without counting dated changes', async () => {
    const { user, db } = open(<AreasPage />);
    await user.click(await screen.findByRole('button', { name: 'Delete Central region' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Delete Central region?' }));
    await user.click(dialog.getByRole('button', { name: 'Yes, delete it' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('It cannot be deleted: work locations, also closed ones, are in it.');
    await user.click(dialog.getByRole('button', { name: 'Switch it off instead' }));

    const off = within(await screen.findByRole('dialog', { name: 'Switch off Central region?' }));
    expect(off.getByText(/The work locations in it \(1\) stay as they are/)).toBeInTheDocument();
    expect(off.queryByText(/dated change/)).not.toBeInTheDocument();
    await user.click(off.getByRole('button', { name: 'Switch off' }));
    expect(await screen.findByText('Switched off. The work locations in it stay as they are.')).toBeInTheDocument();
    expect(db.catalogues.areas[0]!.active).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Delete Emirates region' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, delete it' }));
    expect(await screen.findByText('Deleted.')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'Emirates region' })).not.toBeInTheDocument());
  }, 40_000);

  it('shows a reader the areas without any action, and a reader of some employees the reach note', async () => {
    const { unmount } = open(<AreasPage />, { permissions: READER });
    expect(await screen.findByRole('heading', { name: 'Central region' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add area|^Edit|^Switch|^Delete/ })).not.toBeInTheDocument();
    unmount();

    open(<AreasPage />, { prepare: (db) => (db.list.limited = true) });
    expect(await screen.findByText(/You see only the employees in your reach/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add area|^Edit|^Switch|^Delete/ })).not.toBeInTheDocument();
  });

  it('starts from the empty state, and shows the denied state when the list may not be read', async () => {
    const { user, unmount } = open(<AreasPage />, { prepare: (db) => (db.catalogues.areas = []) });
    expect(await screen.findByText('No areas yet')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Add area' }));
    expect(await screen.findByRole('dialog', { name: 'Add area' })).toBeInTheDocument();
    unmount();

    open(<AreasPage />, { extra: [http.get('*/v1/people/areas', () => errorBody(403, 'FORBIDDEN'))] });
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });
});

describe('the area and time zone of a work location (T-0249 S2)', () => {
  it('offers only switched-on areas, and saves an area and a time zone of its own', async () => {
    const { user, db } = open(<WorkLocationsPage />);
    await screen.findByRole('heading', { name: 'Head office' });
    expect(cardOf('Head office').getByText('Central region')).toBeInTheDocument();

    await user.click(cardOf('Head office').getByRole('button', { name: 'Edit Head office' }));
    const dialog = within(await screen.findByRole('dialog'));
    const area = dialog.getByLabelText(/^Area/);
    // The server's order: switched-on first, then by Arabic name; the switched-off Northern region is not offered.
    await waitFor(() => expect(optionsOf(area)).toEqual(['No area', 'Western region', 'Central region', 'Emirates region']));
    expect(area).toHaveValue(db.catalogues.areas[0]!.id);
    const zone = dialog.getByLabelText(/^Time zone/);
    expect(zone).toHaveValue('');
    expect(dialog.getByText(/The time zone decides when the attendance day starts and ends for the people who work here/)).toBeInTheDocument();

    await user.selectOptions(area, db.catalogues.areas[2]!.id);
    await user.selectOptions(zone, 'Asia/Dubai');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location saved.')).toBeInTheDocument();
    const place = db.job.locations[0]!;
    expect(db.catalogues.placeAreas.get(place.id)).toBe(db.catalogues.areas[2]!.id);
    expect(place.time_zone).toBe('Asia/Dubai');
    expect(await cardOf('Head office').findByText('Emirates region')).toBeInTheDocument();
    expect(cardOf('Head office').getByText('Dubai (Asia/Dubai)')).toBeInTheDocument();
  }, 40_000);

  it('keeps a switched-off area marked, and says so when the chosen area was switched off meanwhile', async () => {
    const { user, db } = open(<WorkLocationsPage />, { prepare: (people) => (people.catalogues.areas[1]!.active = false) });
    await screen.findByRole('heading', { name: 'Jeddah branch' });
    expect(cardOf('Jeddah branch').getByText('Western region (switched off)')).toBeInTheDocument();
    await user.click(cardOf('Jeddah branch').getByRole('button', { name: 'Edit Jeddah branch' }));
    const jeddah = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(optionsOf(jeddah.getByLabelText(/^Area/))).toEqual(['No area', 'Central region', 'Emirates region', 'Western region (switched off)']));
    // Kept as it is, it saves.
    await user.click(jeddah.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location saved.')).toBeInTheDocument();
    expect(db.catalogues.placeAreas.get(db.job.locations[1]!.id)).toBe(db.catalogues.areas[1]!.id);

    await user.click(cardOf('Head office').getByRole('button', { name: 'Edit Head office' }));
    const head = within(await screen.findByRole('dialog'));
    const area = head.getByLabelText(/^Area/);
    await head.findByRole('option', { name: 'Emirates region' });
    await user.selectOptions(area, db.catalogues.areas[2]!.id);
    db.catalogues.areas[2]!.active = false;
    await user.click(head.getByRole('button', { name: 'Save' }));
    expect(await head.findByText(/This area is switched off, so it cannot be chosen for a work location\./)).toBeInTheDocument();
    expect(db.catalogues.placeAreas.get(db.job.locations[0]!.id)).toBe(db.catalogues.areas[0]!.id);
  }, 40_000);

  it('says in Arabic when the time zone is not known', async () => {
    const { user } = open(<WorkLocationsPage />, {
      locale: 'ar',
      extra: [http.put('*/v1/people/work-locations/:location', () => errorBody(400, 'VALIDATION_FAILED', [{ field: 'time_zone', code: 'INVALID_FORMAT' }]))],
    });
    await user.click(await screen.findByRole('button', { name: 'تعديل المقر الرئيسي' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^التوقيت/), 'Asia/Dubai');
    expect(dialog.getByRole('option', { name: 'دبي (Asia/Dubai)' })).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText('هذا التوقيت غير معروف. اختر واحدًا من القائمة.')).toBeInTheDocument();
  }, 40_000);
});

describe('the employee list', () => {
  it('shows the area column, sorts by it and filters by area', async () => {
    const asked = recorder();
    const { user, db } = await openList({ extra: asked.handlers, count: 8 });
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('checkbox', { name: 'المنطقة' }));
    await waitFor(() => expect(heads()).toContain('المنطقة'));
    expect(within(screen.getByRole('table')).getAllByText('المنطقة الوسطى').length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));

    await user.click(screen.getByRole('button', { name: 'فرز حسب المنطقة' }));
    await waitFor(() => expect(asked.lists.at(-1)!.get('sort')).toBe('AREA'));
    // Employees without a work location (E1003, E1006) have no area: last.
    await waitFor(() => expect(codes().slice(-2)).toEqual(['E1003', 'E1006']));

    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    const filter = await screen.findByRole('combobox', { name: 'المنطقة' });
    await within(filter).findByRole('option', { name: 'المنطقة الشمالية (موقوفة)' });
    await user.selectOptions(filter, db.catalogues.areas[0]!.id);
    await waitFor(() => expect(asked.lists.at(-1)!.get('area_id')).toBe(db.catalogues.areas[0]!.id));
    // The head office (Central) has employees 0, 4 and 6.
    await waitFor(() => expect(codes()).toEqual(['E1001', 'E1005', 'E1007']));
    expect(await screen.findByRole('button', { name: 'إزالة تصفية «المنطقة»' })).toBeInTheDocument();
  }, 60_000);
});
