import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { legalEntity, page } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { CompanyPage } from './CompanyPage';

const PROFILE = { display_name_ar: 'شركة تجريبية', display_name_en: 'Demo Co.' };

function api(overrides: Parameters<typeof fakeApi>[0] = {}) {
  return fakeApi({
    'GET /v1/tenancy/company-profile': () => jsonResponse(200, PROFILE),
    'GET /v1/tenancy/legal-entities': () => jsonResponse(200, page([legalEntity()])),
    ...overrides,
  });
}

describe('Company profile tab', () => {
  it('shows the names in Arabic RTL, with the settings pointer', async () => {
    const { client } = api();
    renderScreen(<CompanyPage />, { client });
    expect(screen.getByRole('heading', { level: 1, name: 'بيانات الشركة' })).toBeInTheDocument();
    expect(await screen.findByText('شركة تجريبية')).toBeInTheDocument();
    expect(screen.getByText('Demo Co.')).toHaveAttribute('dir', 'ltr');
    expect(screen.getByRole('link', { name: 'فتح الإعدادات' })).toHaveAttribute('href', '/admin/settings');
  });

  it('shows the loading skeleton first', () => {
    const { client } = api({ 'GET /v1/tenancy/company-profile': () => new Promise<Response>(() => {}) });
    renderScreen(<CompanyPage />, { client });
    expect(screen.getByRole('status')).toHaveAttribute('aria-busy', 'true');
  });

  it('marks a name that was never set', async () => {
    const { client } = api({
      'GET /v1/tenancy/company-profile': () => jsonResponse(200, { display_name_ar: null, display_name_en: null }),
    });
    renderScreen(<CompanyPage />, { client, locale: 'en' });
    expect(await screen.findAllByText('Not set')).toHaveLength(2);
  });

  it('edits and saves trimmed names with PUT', async () => {
    const { client, requests } = api({
      'PUT /v1/tenancy/company-profile': (request) => jsonResponse(200, request.body),
    });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit company details' }));
    const english = screen.getByLabelText(/Company name \(English\)/);
    await user.clear(english);
    await user.type(english, '  New Demo Co.  ');
    await user.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('New Demo Co.')).toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
    // Focus goes back to "Edit", not to <body>.
    expect(screen.getByRole('button', { name: 'Edit company details' })).toHaveFocus();
    const put = requests.find((r) => r.method === 'PUT');
    expect(put?.body).toEqual({ display_name_ar: 'شركة تجريبية', display_name_en: 'New Demo Co.' });
  });

  it('blocks an empty name before calling the API', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit company details' }));
    const arabic = screen.getByLabelText(/Company name \(Arabic\)/);
    // Opening the form moves focus into it; required fields are announced as required.
    expect(arabic).toHaveFocus();
    expect(arabic).toHaveAttribute('aria-required', 'true');
    await user.clear(arabic);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(arabic).toHaveAttribute('aria-invalid', 'true');
    expect(arabic).toHaveAccessibleDescription('Enter 1 to 200 characters.');
    expect(requests.some((r) => r.method === 'PUT')).toBe(false);
  });

  it('keeps the values and explains a 403 on save', async () => {
    const { client } = api({ 'PUT /v1/tenancy/company-profile': () => errorResponse(403, 'FORBIDDEN') });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit company details' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent("You don't have permission to make this change");
    expect(screen.getByLabelText(/Company name \(English\)/)).toHaveValue('Demo Co.');
  });

  it('shows the denied state (no data) on 403', async () => {
    const { client } = api({ 'GET /v1/tenancy/company-profile': () => errorResponse(403, 'FORBIDDEN') });
    renderScreen(<CompanyPage />, { client });
    expect(await screen.findByRole('heading', { name: 'لا تملك صلاحية لعرض هذه الصفحة' })).toBeInTheDocument();
    expect(screen.queryByText('شركة تجريبية')).not.toBeInTheDocument();
  });

  it('shows "session ended" with the reference on 401 (until sign-in exists)', async () => {
    const { client } = api({ 'GET /v1/tenancy/company-profile': () => errorResponse(401, 'UNAUTHENTICATED') });
    renderScreen(<CompanyPage />, { client, locale: 'en' });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Your session has ended');
    expect(alert).toHaveTextContent('0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f');
  });

  it('retries after a network failure', async () => {
    const { client } = api({
      'GET /v1/tenancy/company-profile': (_r, call) =>
        call === 0 ? Promise.reject(new TypeError('offline')) : jsonResponse(200, PROFILE),
    });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    expect(await screen.findByRole('alert')).toHaveTextContent("We couldn't reach the server");
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Demo Co.')).toBeInTheDocument();
  });

  it('read-only users see no edit button and a note', async () => {
    const { client } = api();
    renderScreen(<CompanyPage />, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.companyRead]) });
    expect(await screen.findByText('Demo Co.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit company details' })).not.toBeInTheDocument();
    expect(screen.getByText(/You can view the company details only/)).toBeInTheDocument();
  });
});

async function openEntitiesTab(user: ReturnType<typeof renderScreen>['user']) {
  await user.click(await screen.findByRole('tab', { name: /Legal entities/ }));
}

describe('Legal entities tab', () => {
  it('lists entities with LTR identifiers and a status with text', async () => {
    const { client } = api();
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    const table = await screen.findByRole('table', { name: 'Legal entities' });
    const row = within(table).getByRole('row', { name: /Demo Trading Co\./ });
    expect(within(row).getByText('7000000001')).toHaveAttribute('dir', 'ltr');
    expect(within(row).getByText('Active')).toBeInTheDocument();
    expect(within(row).getByRole('button', { name: 'Edit Demo Trading Co.' })).toBeInTheDocument();
  });

  it('shows the empty state with the add action', async () => {
    const { client } = api({ 'GET /v1/tenancy/legal-entities': () => jsonResponse(200, page([])) });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    expect(await screen.findByText(/No legal entities yet/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add legal entity' })).toBeInTheDocument();
  });

  it('one failing tab does not blank the other', async () => {
    const { client } = api({ 'GET /v1/tenancy/legal-entities': () => errorResponse(500, 'INTERNAL') });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    expect(await screen.findByText('Demo Co.')).toBeInTheDocument();
    await openEntitiesTab(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('A system error occurred');
  });

  it('adds an entity: empty optional fields are sent as null', async () => {
    const created = legalEntity({ id: '55555555-5555-4555-8555-555555555555', name_ar: 'فرع تجريبي', name_en: 'Demo Branch', unified_number: '7000000002' });
    const { client, requests } = api({ 'POST /v1/tenancy/legal-entities': () => jsonResponse(201, created) });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Add legal entity' }));
    const drawer = await screen.findByRole('dialog', { name: 'Add legal entity' });
    await user.type(within(drawer).getByLabelText(/Name \(Arabic\)/), 'فرع تجريبي');
    await user.type(within(drawer).getByLabelText(/Name \(English\)/), 'Demo Branch');
    await user.type(within(drawer).getByLabelText(/Unified establishment number/), '7000000002');
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(screen.getByText('Legal entity added.')).toBeInTheDocument();
    expect(screen.getByRole('row', { name: /Demo Branch/ })).toBeInTheDocument();
    const post = requests.find((r) => r.method === 'POST');
    expect(post?.body).toMatchObject({
      name_ar: 'فرع تجريبي',
      name_en: 'Demo Branch',
      status: 'ACTIVE',
      unified_number: '7000000002',
      cr_number: null,
      address_city: null,
    });
  });

  it('checks the contract patterns before sending', async () => {
    const { client, requests } = api();
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Add legal entity' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByLabelText(/Name \(Arabic\)/), 'فرع');
    await user.type(within(drawer).getByLabelText(/Name \(English\)/), 'Branch');
    await user.type(within(drawer).getByLabelText(/Unified establishment number/), '8000000002');
    await user.type(within(drawer).getByLabelText(/MHRSD labor office code/), '12');
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));

    const unified = within(drawer).getByLabelText(/Unified establishment number/);
    expect(unified).toHaveAttribute('aria-invalid', 'true');
    expect(unified).toHaveAccessibleDescription(/starts with 7/);
    expect(within(drawer).getByLabelText(/MHRSD file sequence/)).toHaveAccessibleDescription(/or neither/);
    expect(requests.some((r) => r.method === 'POST')).toBe(false);
  });

  it('shows the server duplicate (409) under the unified number', async () => {
    const { client } = api({
      'PUT /v1/tenancy/legal-entities/11111111-1111-4111-8111-111111111111': () =>
        errorResponse(409, 'CONFLICT', [{ field: 'unified_number', code: 'DUPLICATE' }]),
    });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Edit Demo Trading Co.' }));
    const drawer = await screen.findByRole('dialog', { name: 'Edit legal entity' });
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));
    const unified = await within(drawer).findByLabelText(/Unified establishment number/);
    await waitFor(() => expect(unified).toHaveAccessibleDescription(/already has this unified number/));
    expect(within(drawer).getByRole('alert')).toBeInTheDocument();
  });

  it('loads more with the cursor and appends', async () => {
    const second = legalEntity({ id: '66666666-6666-4666-8666-666666666666', name_en: 'Second Demo', name_ar: 'كيان ثانٍ' });
    const { client, requests } = api({
      'GET /v1/tenancy/legal-entities': (request) =>
        request.query.get('cursor') === 'c2'
          ? jsonResponse(200, page([second]))
          : jsonResponse(200, page([legalEntity()], 'c2')),
    });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Load more' }));
    expect(await screen.findByRole('row', { name: /Second Demo/ })).toBeInTheDocument();
    expect(screen.getByRole('row', { name: /Demo Trading Co\./ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Load more' })).not.toBeInTheDocument();
    expect(requests.filter((r) => r.path === '/v1/tenancy/legal-entities').map((r) => r.query.get('limit'))).toEqual([
      '50',
      '50',
    ]);
  });

  it('an entity added while "load more" is pending stays, and shows once when the page also has it (QA #187 F1/F4)', async () => {
    const created = legalEntity({ id: '55555555-5555-4555-8555-555555555555', name_ar: 'فرع تجريبي', name_en: 'Demo Branch', unified_number: '7000000002' });
    const second = legalEntity({ id: '66666666-6666-4666-8666-666666666666', name_en: 'Second Demo', name_ar: 'كيان ثانٍ' });
    let releaseMore: () => void = () => undefined;
    const moreArrived = new Promise<void>((resolve) => (releaseMore = resolve));
    const { client } = api({
      'GET /v1/tenancy/legal-entities': async (request) => {
        if (request.query.get('cursor') !== 'c2') return jsonResponse(200, page([legalEntity()], 'c2'));
        await moreArrived;
        return jsonResponse(200, page([second, created]));
      },
      'POST /v1/tenancy/legal-entities': () => jsonResponse(201, created),
    });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Load more' }));

    await user.click(screen.getByRole('button', { name: 'Add legal entity' }));
    const drawer = await screen.findByRole('dialog', { name: 'Add legal entity' });
    await user.type(within(drawer).getByLabelText(/Name \(Arabic\)/), 'فرع تجريبي');
    await user.type(within(drawer).getByLabelText(/Name \(English\)/), 'Demo Branch');
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    releaseMore();
    expect(await screen.findByRole('row', { name: /Second Demo/ })).toBeInTheDocument();
    expect(screen.getAllByRole('row', { name: /Demo Branch/ })).toHaveLength(1);
    expect(screen.getByRole('row', { name: /Demo Trading Co\./ })).toBeInTheDocument();
  });

  it('converts Arabic-Indic digits in identifier fields instead of rejecting them (QA #187 F5)', async () => {
    const { client, requests } = api({ 'POST /v1/tenancy/legal-entities': () => jsonResponse(201, legalEntity()) });
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(user);
    await user.click(await screen.findByRole('button', { name: 'Add legal entity' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByLabelText(/Name \(Arabic\)/), 'فرع');
    await user.type(within(drawer).getByLabelText(/Name \(English\)/), 'Branch');
    await user.type(within(drawer).getByLabelText(/Unified establishment number/), '٧٠٠٠٠٠٠٠٠٢');
    await user.click(within(drawer).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(requests.some((r) => r.method === 'POST')).toBe(true));
    expect(requests.find((r) => r.method === 'POST')?.body).toMatchObject({ unified_number: '7000000002' });
  });

  it('read-only: no add or edit buttons', async () => {
    const { client } = api();
    const { user } = renderScreen(<CompanyPage />, {
      client,
      locale: 'en',
      permissions: grantedPermissions([PERMISSION.companyRead]),
    });
    await openEntitiesTab(user);
    expect(await screen.findByRole('table')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add legal entity' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Edit / })).not.toBeInTheDocument();
  });
});

describe('links into the legal entities (T-0244 S9a: the bank file header)', () => {
  it('opens the legal entities tab with ?tab=entities, with the bank and working day fields', async () => {
    window.history.replaceState(null, '', '/admin/company?tab=entities');
    const { client } = api();
    const { user } = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit Demo Trading Co.' }));
    const drawer = within(await screen.findByRole('dialog', { name: 'Edit legal entity' }));
    expect(drawer.getByLabelText(/Usual working hours a day/)).toHaveValue('8');
    expect(drawer.getByLabelText(/Establishment ID at the payroll bank/)).toHaveAccessibleDescription(/up to 24/);
    window.history.replaceState(null, '', '/');
  });
});

describe('the payroll IBAN of a legal entity (#818, the bank file header [BANK-ACC])', () => {
  const ID = '11111111-1111-4111-8111-111111111111';
  // A synthetic Saudi IBAN with correct check digits.
  const IBAN = 'SA03 8000 0000 6080 1016 7519';

  async function openEdit(client: ReturnType<typeof api>['client']) {
    const rendered = renderScreen(<CompanyPage />, { client, locale: 'en' });
    await openEntitiesTab(rendered.user);
    await rendered.user.click(await screen.findByRole('button', { name: 'Edit Demo Trading Co.' }));
    return { ...rendered, drawer: within(await screen.findByRole('dialog', { name: 'Edit legal entity' })) };
  }

  it('saves the entity, then the IBAN by its own write; never shown whole again', async () => {
    const { client, requests } = api({
      [`PUT /v1/tenancy/legal-entities/${ID}`]: () => jsonResponse(200, legalEntity()),
      [`PUT /v1/tenancy/legal-entities/${ID}/payroll-iban`]: () => jsonResponse(200, legalEntity({ payroll_iban_last4: '7519' })),
    });
    const { user, drawer } = await openEdit(client);
    const field = drawer.getByLabelText(/^Payroll account IBAN/);
    expect(field).toHaveValue('');
    await user.type(field, IBAN);
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const order = requests.filter((r) => r.method === 'PUT').map((r) => r.path);
    expect(order).toEqual([`/v1/tenancy/legal-entities/${ID}`, `/v1/tenancy/legal-entities/${ID}/payroll-iban`]);
    expect(requests.find((r) => r.path.endsWith('/payroll-iban'))?.body).toEqual({ payroll_iban: 'SA0380000000608010167519' });
  });

  it('refuses a wrong IBAN before sending anything', async () => {
    const { client, requests } = api();
    const { user, drawer } = await openEdit(client);
    const field = drawer.getByLabelText(/^Payroll account IBAN/);
    await user.type(field, 'SA03 8000 0000 6080 1016 7518');
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    // Right shape, wrong check digits.
    expect(field).toHaveAccessibleDescription(/This IBAN fails its check/);
    await user.clear(field);
    await user.type(field, 'SA03 8000');
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    expect(field).toHaveAccessibleDescription(/A Saudi IBAN is SA then 22 digits/);
    expect(requests.some((r) => r.method === 'PUT')).toBe(false);
  });

  it('keeps the IBAN on file when left empty, and removes it only when asked', async () => {
    const onFile = legalEntity({ payroll_iban_last4: '7519' });
    const { client, requests } = api({
      'GET /v1/tenancy/legal-entities': () => jsonResponse(200, page([onFile])),
      [`PUT /v1/tenancy/legal-entities/${ID}`]: () => jsonResponse(200, onFile),
      [`PUT /v1/tenancy/legal-entities/${ID}/payroll-iban`]: () => jsonResponse(200, legalEntity({ payroll_iban_last4: null })),
    });
    const { user, drawer } = await openEdit(client);
    expect(drawer.getByLabelText(/^Payroll account IBAN/)).toHaveAccessibleDescription(/ends in 7519/);
    await user.click(drawer.getByRole('checkbox', { name: 'Remove the IBAN on file (ends in 7519) when saving' }));
    expect(drawer.getByText(/this entity's bank file has no account to debit/)).toBeInTheDocument();
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(requests.find((r) => r.path.endsWith('/payroll-iban'))?.body).toEqual({ payroll_iban: null });
  });

  it('a failure other than the number: save again or enter it later; closing still lists the saved entity', async () => {
    const { client } = api({
      [`PUT /v1/tenancy/legal-entities/${ID}`]: () => jsonResponse(200, legalEntity({ name_en: 'Renamed Co.' })),
      [`PUT /v1/tenancy/legal-entities/${ID}/payroll-iban`]: () => errorResponse(500, 'INTERNAL'),
    });
    const { user, drawer } = await openEdit(client);
    await user.type(drawer.getByLabelText(/^Payroll account IBAN/), IBAN);
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    expect(await drawer.findByRole('alert')).toHaveTextContent("The legal entity's details were saved, but the IBAN was not. Save again, or close and enter it later.");
    await user.click(drawer.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(screen.getByRole('row', { name: /Renamed Co\./ })).toBeInTheDocument();
  });

  it('says when the entity was saved but the server refused the IBAN', async () => {
    const { client } = api({
      [`PUT /v1/tenancy/legal-entities/${ID}`]: () => jsonResponse(200, legalEntity()),
      [`PUT /v1/tenancy/legal-entities/${ID}/payroll-iban`]: () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'payroll_iban', code: 'INVALID_FORMAT' }]),
    });
    const { user, drawer } = await openEdit(client);
    await user.type(drawer.getByLabelText(/^Payroll account IBAN/), IBAN);
    await user.click(drawer.getByRole('button', { name: 'Save' }));
    // One true sentence (the entity WAS saved), never the general "nothing was saved"; focus on the IBAN.
    const alert = await drawer.findByRole('alert');
    expect(alert).toHaveTextContent("The legal entity's details were saved, but the IBAN was not: the number isn't valid. Correct it and save again.");
    expect(drawer.getAllByRole('alert')).toHaveLength(1);
    const field = drawer.getByLabelText(/^Payroll account IBAN/);
    expect(field).toHaveAccessibleDescription(/This IBAN fails its check/);
    await waitFor(() => expect(field).toHaveFocus());
  });
});
