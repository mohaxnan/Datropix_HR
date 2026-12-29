import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { AssetPage } from './AssetPage';
import { AssetsPage } from './AssetsPage';
import { AssignmentsPage } from './AssignmentsPage';
import { CustodyTypesPage } from './TypesPage';
import { typeFormOf, validateType, validateUndertaking } from './custodyModel';
import type { CustodyUndertaking } from './custodyTypes';

// What HR keeps in order (T-0154 W2b): types and undertaking, the catalogue, one item, what is with employees.
vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.custodyAssetRead, PERMISSION.custodyAssignmentRead];
const HR = grantedPermissions([...READ, PERMISSION.custodyAssetManage, PERMISSION.custodyAssignmentManage]);
const CAR = 'سيارة خدمة';
const today = todayCivilDate();

/** The signed-in officer is employee 6, who holds nothing. */
function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createCustodyDb({ people });
  db.meEmployeeId = people.employees[5]!.id;
  const asked: URL[] = [];
  const client = createMockApiClient([
    http.get('*/v1/custody/assignments', ({ request }) => void asked.push(new URL(request.url))),
    ...extra,
    http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.meEmployeeId })),
    http.get('*/v1/tenancy/legal-entities', () =>
      HttpResponse.json({
        items: [
          { id: 'e1', name_ar: 'منشأة أ', name_en: 'Entity A' },
          { id: 'e2', name_ar: 'منشأة ب', name_en: 'Entity B' },
        ],
        page: { has_more: false, next_cursor: null },
      }),
    ),
    ...createPeopleHandlers(people),
    ...createCustodyHandlers(db),
  ]);
  const show = (page: React.ReactElement, locale: 'ar' | 'en' = 'en', permissions = HR) => renderScreen(page, { client, permissions, locale });
  return { db, people, asked, show, car: db.assets.find((asset) => asset.asset_code === 'CAR-01')!, carWith: db.assignments[2]! };
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('types', () => {
  it('adds one of the company, with its accessories and usual time; a name is used once', async () => {
    const api = setup();
    const { user } = api.show(<CustodyTypesPage />);
    await user.click(await screen.findByRole('button', { name: 'Add a type' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a type' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(3);
    await user.selectOptions(within(dialog).getByLabelText(/^Category/), 'LAPTOP');
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'حاسب محمول');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Design laptop');
    await user.type(within(dialog).getByLabelText('Another accessory'), 'Pen{Enter}');
    await user.type(within(dialog).getByLabelText(/^Usual time/), '٢٤');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('You already have a type with this name.')).toBeVisible();
    await user.clear(within(dialog).getByLabelText(/^Name in Arabic/));
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'حاسب للتصميم');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('heading', { name: 'حاسب للتصميم' })).toBeVisible();
    expect(api.db.types.at(-1)).toMatchObject({ category: 'LAPTOP', name_en: 'Design laptop', accessories: ['Pen'], return_months: 24, undertaking_required: true, built_in: false });
  });

  it('archives one: no new item can have it, the existing ones keep it', async () => {
    const api = setup();
    const { user } = api.show(<CustodyTypesPage />);
    await user.click(await screen.findByRole('button', { name: 'Edit سيارة' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit “سيارة”' });
    expect(within(dialog).queryByLabelText(/^Category/)).toBeNull();
    await user.click(within(dialog).getByRole('checkbox', { name: 'Archive this type' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Archived')).toBeVisible();
    expect(api.db.types.find((type) => type.category === 'VEHICLE')!.active).toBe(false);
    expect(api.car.custody_type?.name_ar).toBe('سيارة');
  });

  it('a new undertaking is a new version, and says whom it concerns', async () => {
    const api = setup();
    const { user } = api.show(<CustodyTypesPage />);
    expect(await screen.findByText(/^Version 1 · since/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Change the text' }));
    const dialog = await screen.findByRole('dialog', { name: 'Change the undertaking' });
    expect(within(dialog).getByText(/Who confirmed before keeps the text he accepted/)).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Save a new version' }));
    expect(within(dialog).getByText('The text has not changed.')).toBeVisible();
    const english = within(dialog).getByLabelText(/^Text in English/);
    await user.clear(english);
    await user.type(english, 'Short');
    await user.click(within(dialog).getByRole('button', { name: 'Save a new version' }));
    expect(within(dialog).getByText('The text has 10 to 2000 characters.')).toBeVisible();
    await user.type(english, ' but long enough now.');
    await user.click(within(dialog).getByRole('button', { name: 'Save a new version' }));
    expect(await screen.findByText(/^Version 2 · since/)).toBeVisible();
    expect(api.db.undertakings).toHaveLength(2);
    // The wording before it can still be read, for who accepted it.
    await user.click(await screen.findByRole('button', { name: 'Earlier wordings' }));
    const earlier = await screen.findByRole('dialog', { name: 'Earlier wordings' });
    expect(await within(earlier).findByText(/I undertake to look after this item/)).toBeVisible();
    expect(within(earlier).getByText(/^Version 1 · since/)).toBeVisible();
    expect(within(earlier).queryByText(/but long enough now/)).toBeNull();
  });

  it('a reader sees them and changes nothing; in Arabic', async () => {
    setup().show(<CustodyTypesPage />, 'ar', grantedPermissions(READ));
    expect(await screen.findByRole('heading', { name: 'حاسب محمول' })).toBeVisible();
    expect(await screen.findByText(/^النسخة 1/)).toBeVisible();
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('the catalogue', () => {
  it('finds by number or name, and by type; an empty search shows everything again', async () => {
    const api = setup();
    const { user } = api.show(<AssetsPage />);
    const rows = async (n: number) => waitFor(() => expect(within(screen.getByRole('table', { name: 'Custody assets' })).getAllByRole('row')).toHaveLength(1 + n));
    await screen.findByRole('table');
    await rows(5);
    const search = screen.getByRole('searchbox');
    await user.type(search, 'sn-test{Enter}');
    await rows(1);
    await user.clear(search);
    await rows(5);
    await user.selectOptions(screen.getByLabelText('Type'), api.db.types.find((type) => type.category === 'PHONE')!.id);
    await rows(2);
    await user.type(search, 'nothing like it{Enter}');
    expect(await screen.findByText('No assets match')).toBeVisible();
  });

  it('a new asset gets a type of the company, and its number its name', async () => {
    const api = setup();
    api.db.types.push({ ...api.db.types.find((type) => type.category === 'VEHICLE')!, id: 'c2000000-0000-4000-8000-0000000000ff', name_ar: 'شاحنة', name_en: 'Truck', built_in: false });
    const { user } = api.show(<AssetsPage />);
    await user.click(await screen.findByRole('button', { name: 'Add an asset' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add an asset' });
    const type = within(dialog).getByLabelText(/^Type/);
    await waitFor(() => expect(within(type).getByRole('option', { name: 'Truck' })).toBeInTheDocument());
    await user.selectOptions(type, 'Truck');
    await user.type(within(dialog).getByLabelText(/^Asset number/), 'TR-1');
    await user.type(within(dialog).getByLabelText(/^Description/), 'Truck 1');
    await user.type(within(dialog).getByLabelText('Plate number'), 'ABC 1234');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(api.db.assets.at(-1)).toMatchObject({ asset_code: 'TR-1', category: 'VEHICLE', serial_number: 'ABC 1234', custody_type: { name_en: 'Truck' } }));
  });
});

describe('what is not asked or not offered', () => {
  it('without the right to assignments neither the history nor the undertaking is asked for', async () => {
    const seen: string[] = [];
    const api = setup([http.get('*/v1/custody/*', ({ request }) => void seen.push(new URL(request.url).pathname))]);
    const few = grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssetRead]);
    const item = api.show(<AssetPage id={api.car.id} />, 'en', few);
    expect(await screen.findByRole('heading', { level: 1, name: CAR })).toBeVisible();
    item.unmount();
    api.show(<CustodyTypesPage />, 'en', few);
    expect(await screen.findByRole('heading', { name: 'حاسب محمول' })).toBeVisible();
    expect(seen.some((path) => path.endsWith('/types'))).toBe(true);
    expect(seen.filter((path) => /undertaking|assignments/.test(path))).toEqual([]);
  });

  it('until it is known who is signed in, nothing can be taken back', async () => {
    let tell = () => {};
    const known = new Promise<void>((resolve) => (tell = resolve));
    const api = setup([http.get('*/v1/leave/me', async () => void (await known))]);
    api.show(<AssetPage id={api.car.id} />);
    const history = await screen.findByRole('table', { name: 'Who had it' });
    expect(within(history).getByRole('rowheader')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Return' })).toBeNull();
    tell();
    expect(await screen.findByRole('button', { name: 'Return' })).toBeVisible();
  });
});

describe('one item', () => {
  it('shows what it is, who has it, and everybody who had it', async () => {
    const api = setup();
    api.show(<AssetPage id={api.car.id} />);
    expect(await screen.findByRole('heading', { level: 1, name: CAR })).toBeVisible();
    const details = within(screen.getByRole('region', { name: 'Details of the asset' }));
    expect(details.getByText('Plate number')).toBeVisible();
    expect(details.getByText('60,000.00')).toBeVisible();
    const history = await screen.findByRole('table', { name: 'Who had it' });
    expect(within(history).getByRole('rowheader')).toHaveTextContent(api.people.employees[1]!.full_name_en!);
    // Taking back and passing on stand once: beside the holder.
    expect(screen.getAllByRole('button', { name: 'Return' })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: 'Transfer' })).toHaveLength(1);
  });

  it('to maintenance and back', async () => {
    const api = setup();
    const card = api.db.assets.find((asset) => asset.asset_code === 'AC-0007')!;
    const { user } = api.show(<AssetPage id={card.id} />);
    await user.click(await screen.findByRole('button', { name: 'Send to maintenance' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Send to maintenance' }));
    expect(await screen.findByText(/is in maintenance and can't be handed over/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Hand over' })).toBeNull();
    expect(card).toMatchObject({ state: 'MAINTENANCE', status: 'RETIRED' });
    await user.click(screen.getByRole('button', { name: 'Back from maintenance' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, make it available' }));
    expect(await screen.findByRole('button', { name: 'Hand over' })).toBeVisible();
  });

  it('a page of an item that does not exist leads back to the catalogue', async () => {
    setup().show(<AssetPage id="c0000000-0000-4000-8000-00000000dead" />, 'ar');
    expect(await screen.findByRole('link', { name: 'العودة إلى الأصول' })).toHaveAttribute('href', '/custody/assets');
  });
});

describe('what is with employees', () => {
  it('counts what waits, and narrows by type, entity and expected return', async () => {
    const api = setup();
    api.carWith.expected_return_on = addDays(today, -3);
    const { user } = api.show(<AssignmentsPage />);
    expect(await screen.findByRole('button', { name: 'Everything with employees (3)' })).toHaveAttribute('aria-pressed', 'true');
    await user.click(screen.getByRole('button', { name: 'Return overdue (1)' }));
    const table = await screen.findByRole('table', { name: 'Items with employees' });
    await waitFor(() => expect(within(table).getAllByRole('row')).toHaveLength(2));
    expect(within(table).getByRole('link', { name: CAR })).toBeVisible();
    expect(api.asked.at(-1)!.searchParams.get('expected_before')).toBe(addDays(today, -1));

    await user.selectOptions(await screen.findByLabelText('Legal entity'), 'Entity B');
    await waitFor(() => expect(api.asked.at(-1)!.searchParams.get('legal_entity_id')).toBe('e2'));
    // The server counts the whole company: beside a filter the numbers are left out.
    expect(screen.getByRole('button', { name: 'Return overdue' })).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Clear the filters' }));
    expect(await screen.findByRole('button', { name: 'Return overdue (1)' })).toBeVisible();
  });

  it('offers the legal entities of every page of the list', async () => {
    const api = setup([
      http.get('*/v1/tenancy/legal-entities', ({ request }) => {
        const at = Number(new URL(request.url).searchParams.get('cursor') ?? 0);
        const page = { has_more: at < 2, next_cursor: at < 2 ? String(at + 1) : null };
        return HttpResponse.json({ items: [{ id: `e${at}`, name_ar: `منشأة ${at}`, name_en: `Entity ${at}` }], page });
      }),
    ]);
    api.show(<AssignmentsPage />);
    const choice = await screen.findByLabelText('Legal entity');
    expect(within(choice).getAllByRole('option').slice(1).map((option) => option.textContent)).toEqual(['Entity 0', 'Entity 1', 'Entity 2']);
  });

  it('moves the expected return, never into the past, and takes it away', async () => {
    const api = setup();
    api.carWith.expected_return_on = addDays(today, 30);
    const { user } = api.show(<AssignmentsPage />);
    const row = (await screen.findByRole('link', { name: CAR })).closest('tr')!;
    await user.click(within(row).getByRole('button', { name: 'Return date' }));
    const dialog = await screen.findByRole('dialog', { name: `Return date of ${CAR}` });
    const day = within(dialog).getByLabelText(/^Expected return/);
    await user.clear(day);
    await user.type(day, addDays(today, -1));
    await user.click(within(dialog).getByRole('button', { name: 'Save the date' }));
    expect(within(dialog).getByText("The date can't be before today.")).toBeVisible();
    await user.clear(day);
    await user.click(within(dialog).getByRole('button', { name: 'Save the date' }));
    expect(await screen.findByText(`${CAR} has no return date any more.`)).toBeVisible();
    expect(api.carWith.expected_return_on).toBeNull();
  });
});

describe('rules', () => {
  it('a type: both names, 1 to 120 months or none', () => {
    const base = { ...typeFormOf(null), category: 'KEY' as const, name_ar: ' مفتاح ', name_en: 'Key' };
    expect(validateType(base).body).toMatchObject({ name_ar: 'مفتاح', return_months: null });
    expect(validateType({ ...base, return_months: '0' }).errors.return_months).toBe('error.months');
    expect(validateType({ ...base, return_months: '121' }).errors.return_months).toBe('error.months');
    expect(validateType({ ...base, return_months: 'soon' }).errors.return_months).toBe('error.months');
  });

  it('an undertaking that differs in spaces only is not a new version', () => {
    const current = { text_ar: 'نص التعهد الحالي', text_en: 'The current text' } as CustodyUndertaking;
    expect(validateUndertaking({ text_ar: 'نص التعهد الحالي ', text_en: 'The current text' }, current).body).toBeNull();
  });
});
