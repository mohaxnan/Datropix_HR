import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { usePathname } from '@/app/router';
import { newDraft } from '@/mocks/draftHandlers';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import * as letters from '@/modules/letters/lettersModel';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from '../EmployeeFormPage';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { EmployeesPage } from '../EmployeesPage';
import { DraftListPage } from './DraftListPage';
import { DraftRoutePage } from './DraftRoutePage';
import type { EmployeeDraftData } from './draftsApi';

// A person entered in steps and finished later, and the printed summary of a file (T-0210 slice 3).
vi.setConfig({ testTimeout: 60_000 });

const NEW = '/people/employee-drafts/new';
const full: EmployeeDraftData = {
  step: 'check',
  employee_code: 'E7001',
  first_name_ar: 'ريم',
  family_name_ar: 'النموذجي',
  first_name_en: 'Reem',
  family_name_en: 'Alnamuthaji',
  gender: 'FEMALE',
  nationality: 'SAU',
  national_id: '1000007001',
  hire_date: '2026-02-01',
  legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id,
};

function setup({ draft, days, extra = [] }: { draft?: EmployeeDraftData; days?: number; extra?: RequestHandler[] } = {}) {
  const db = createPeopleDb({ count: 12 });
  if (draft) db.drafts.drafts.push(newDraft(db, draft, { days }));
  const saves: string[] = [];
  const spy = http.all('*/v1/people/employee-drafts*', ({ request }) => {
    if (request.method !== 'GET') saves.push(request.method);
    return undefined;
  });
  return { db, saves, client: createMockApiClient([spy, ...extra, ...createPeopleHandlers(db)]) };
}

/** The route page, the address shown beside it. */
function Where() {
  return <output data-testid="path">{usePathname()}</output>;
}
async function openSteps(options: Parameters<typeof setup>[0] = {}) {
  const made = setup(options);
  const id = made.db.drafts.drafts[0]?.id;
  window.history.replaceState(null, '', id ? `/people/employee-drafts/${id}` : NEW);
  const view = renderScreen(
    <>
      <Where />
      <DraftRoutePage />
    </>,
    { client: made.client },
  );
  await screen.findByRole('navigation', { name: 'خطوات الإدخال' });
  return { ...made, ...view };
}
const step = (name: RegExp) => within(screen.getByRole('navigation', { name: 'خطوات الإدخال' })).getByRole('button', { name });

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
  vi.restoreAllMocks();
});

describe('entering a person in steps', () => {
  it('saves by the button and when a step is left, never while typing, and keeps nothing in the browser', async () => {
    const { user, db, saves } = await openSteps();
    expect(screen.getByText(/لا يُحسب في أي عدد أو تقرير، ولا يُصرف له راتب/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'احفظ' })).toBeDisabled();
    await user.type(screen.getByLabelText(/الاسم الأول \(عربي\)/), 'ريم');
    expect(saves).toEqual([]);
    expect(screen.getByText('فيه ما لم يُحفظ.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    expect(await screen.findByText('حُفظ.')).toBeInTheDocument();
    const id = db.drafts.drafts[0]!.id;
    expect(window.location.pathname).toBe(`/people/employee-drafts/${id}`);
    // The form is still the same one.
    expect(screen.getByLabelText(/الاسم الأول \(عربي\)/)).toHaveValue('ريم');

    await user.type(screen.getByLabelText(/اسم العائلة \(عربي\)/), 'النموذجي');
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByRole('heading', { name: 'العمل' })).toHaveFocus();
    expect(saves).toEqual(['POST', 'PUT']);
    expect(db.drafts.drafts[0]!.data).toMatchObject({ step: 'job', family_name_ar: 'النموذجي' });
    // A step left without a change saves nothing.
    await user.click(step(/الهوية والبنك/));
    await screen.findByRole('heading', { name: 'الهوية والبنك' });
    await user.type(screen.getByLabelText(/رقم الهوية/), '1000007001');
    await user.click(screen.getByRole('button', { name: 'السابق' }));
    await screen.findByRole('heading', { name: 'العمل' });
    expect(saves).toEqual(['POST', 'PUT', 'PUT']);
    const kept = JSON.stringify({ ...window.localStorage }) + JSON.stringify({ ...window.sessionStorage }) + window.location.href;
    expect(kept).not.toMatch(/1000007001|ريم|النموذجي/);
    // Nobody in the employee list.
    expect(db.employees).toHaveLength(12);
  });

  it('opens where it was left, names everything that is left and leads to its field', async () => {
    const { user, db } = await openSteps({ draft: { ...full, step: 'identity', national_id: '12', gender: null, contract: { contract_type: 'INDEFINITE' } } });
    expect(await screen.findByRole('heading', { name: 'الهوية والبنك' })).toBeInTheDocument();
    await user.click(step(/المراجعة/));
    const list = await screen.findByText(/أكمل هذه الحقول أو صحّحها/);
    expect(list).toBeInTheDocument();
    for (const name of ['الجنس', 'رقم الهوية / الإقامة', 'تاريخ البداية', 'ساعات العمل الأسبوعية', 'الراتب الأساسي']) {
      expect(screen.getByRole('button', { name })).toBeInTheDocument();
    }
    await user.click(screen.getByRole('button', { name: 'أضفه موظفًا' }));
    expect(db.drafts.drafts).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'الجنس' }));
    await waitFor(() => expect(screen.getByLabelText(/^الجنس( \*)?$/)).toHaveFocus());
    expect(screen.getByLabelText(/^الجنس( \*)?$/)).toBeInvalid();
  });

  it('finishes with the first contract and opens the new employee', async () => {
    const { user, db } = await openSteps({ draft: full });
    await user.click(step(/العقد والراتب/));
    expect(await screen.findByText(/بلا عقد لا يدخل مسير الرواتب/)).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'أضف عقده الأول الآن' }));
    expect(screen.getByLabelText(/تاريخ البداية/)).toHaveValue('2026-02-01');
    await user.type(screen.getByLabelText(/الراتب الأساسي/), '8000');
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByText('لا ينقص شيء. راجع ثم أضفه.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'أضفه موظفًا' }));
    await waitFor(() => expect(db.employees).toHaveLength(13));
    const made = db.employees.at(-1)!;
    await waitFor(() => expect(screen.getByTestId('path')).toHaveTextContent(`/people/employees/${made.id}`));
    expect(made.employee_code).toBe('E7001');
    expect(db.contracts.get(made.id)![0]).toMatchObject({ basic_salary: 800000, housing_allowance: 0, weekly_hours: 48 });
    expect(db.drafts.drafts).toEqual([]);
  });

  it('pressed twice it makes one person', async () => {
    const { db, saves } = await openSteps({ draft: full });
    const button = await screen.findByRole('button', { name: 'أضفه موظفًا' });
    // Both presses before React can draw the disabled button.
    act(() => {
      button.click();
      button.click();
    });
    await waitFor(() => expect(db.employees).toHaveLength(13));
    await waitFor(() => expect(screen.getByTestId('path')).toHaveTextContent('/people/employees/'));
    expect(saves).toEqual(['POST']);
    expect(db.employees).toHaveLength(13);
  });

  it('shows what only the server knows at its field: the number belongs to another employee', async () => {
    const { user, db } = await openSteps({ draft: { ...full, employee_code: 'E1001' } });
    await user.click(await screen.findByRole('button', { name: 'أضفه موظفًا' }));
    expect(await screen.findByText('هذه القيمة مستخدمة لموظف آخر.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'الرقم الوظيفي' }));
    const code = await screen.findByLabelText(/الرقم الوظيفي/);
    await user.clear(code);
    await user.type(code, 'E7002');
    await user.click(step(/المراجعة/));
    await user.click(await screen.findByRole('button', { name: 'أضفه موظفًا' }));
    await waitFor(() => expect(db.employees.at(-1)!.employee_code).toBe('E7002'));
  });

  it('stops at an amount that is none, and stays where it was when the saving fails', async () => {
    let down = false;
    const broken = http.put('*/v1/people/employee-drafts/:id', () => (down ? errorBody(503, 'SERVICE_UNAVAILABLE') : undefined));
    const { user, saves } = await openSteps({ draft: { ...full, step: 'contract', contract: { contract_type: 'INDEFINITE' } }, extra: [broken] });
    const basic = await screen.findByLabelText(/الراتب الأساسي/);
    await user.type(basic, 'ثمانية');
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    await waitFor(() => expect(basic).toHaveFocus());
    expect(basic).toBeInvalid();
    expect(saves).toEqual([]);
    down = true;
    await user.clear(basic);
    await user.type(basic, '٨٠٠٠');
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByLabelText(/الراتب الأساسي/)).toHaveValue('٨٠٠٠');
    down = false;
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByRole('heading', { name: 'المراجعة' })).toBeInTheDocument();
  });
});

describe('when somebody else was there', () => {
  it('keeps what was typed, adds the colleague’s changes and asks about the same field', async () => {
    const { user, db } = await openSteps({ draft: { ...full, step: 'person' } });
    db.drafts.drafts = db.drafts.drafts.map((one) => ({ ...one, version: 2, data: { ...one.data, mobile: '0500000002', iban: 'SA1', second_name_ar: 'فهد' } }));
    fireEvent.change(await screen.findByLabelText(/^الجوال$/), { target: { value: '0500000001' } });
    await user.type(screen.getByLabelText(/اسم الجد \(عربي\)/), 'علي');
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    const panel = (await screen.findByText(/حُفظت بيانات هذا الشخص من زميل/)).closest('[role="alert"]') as HTMLElement;
    expect(within(panel).getByText('0500000001')).toBeInTheDocument();
    expect(within(panel).getByText('0500000002')).toBeInTheDocument();
    // Still at the step, with both changes.
    expect(screen.getByLabelText(/اسم الجد \(عربي\)/)).toHaveValue('علي');
    expect(screen.getByLabelText(/اسم الأب \(عربي\)/)).toHaveValue('فهد');
    expect(screen.getByLabelText(/^الجوال$/)).toHaveValue('0500000001');
    await user.click(within(panel).getByRole('button', { name: 'خذ المحفوظ في الجوال' }));
    expect(screen.getByLabelText(/^الجوال$/)).toHaveValue('0500000002');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    await waitFor(() => expect(db.drafts.drafts[0]!.data).toMatchObject({ mobile: '0500000002', third_name_ar: 'علي', second_name_ar: 'فهد', iban: 'SA1' }));
    await waitFor(() => expect(screen.queryByText(/حُفظت بيانات هذا الشخص من زميل/)).toBeNull());
  });

  it('a person who is gone can be saved again from what was typed', async () => {
    const { user, db } = await openSteps({ draft: { ...full, step: 'person' } });
    db.drafts.drafts = [];
    await user.type(await screen.findByLabelText(/^الجوال$/), '0500000001');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    expect(await screen.findByText(/ابحث عنه بين الموظفين أولًا/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'احفظه من جديد' }));
    await waitFor(() => expect(db.drafts.drafts[0]?.data).toMatchObject({ mobile: '0500000001', first_name_ar: 'ريم' }));
    await waitFor(() => expect(screen.getByTestId('path')).toHaveTextContent(db.drafts.drafts[0]!.id));
  });

  it('saved again as a new person, he keeps no number that was shown only in part, and is asked for it', async () => {
    const stored = { ...full, step: 'person', national_id: '******7001', iqama_number: '******0001', iban: '********************7519' };
    const { user, db } = await openSteps({ draft: stored });
    db.drafts.drafts = [];
    await user.type(await screen.findByLabelText(/^الجوال$/), '0500000001');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    await user.click(await screen.findByRole('button', { name: 'احفظه من جديد' }));
    expect(await screen.findAllByText(/كان هذا الرقم ظاهراً جزئياً/)).not.toHaveLength(0);
    await waitFor(() => expect(document.activeElement).toHaveAttribute('name', 'id_number'));
    expect(document.activeElement).toHaveValue('');
    expect(db.drafts.drafts).toEqual([]);
    await user.type(document.activeElement!, '1000007001');
    await user.click(screen.getByRole('button', { name: 'احفظه من جديد' }));
    await waitFor(() => expect(db.drafts.drafts[0]?.data).toMatchObject({ mobile: '0500000001', national_id: '1000007001', iqama_number: null, iban: null }));
  });

  it('a save keeps the second identity number and the Hijri birth date as they were stored', async () => {
    // The stored day is not the one our calendar would give: only the stored pair may go back.
    const birth_date = { gregorian: '1990-12-10', hijri: '1411-05-21', calendar_source: 'HIJRI' } as const;
    const { user, db } = await openSteps({ draft: { ...full, step: 'person', iqama_number: '2000000001', birth_date } });
    await user.type(await screen.findByLabelText(/^الجوال$/), '0500000001');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    await waitFor(() => expect(db.drafts.drafts[0]!.data.mobile).toBe('0500000001'));
    expect(db.drafts.drafts[0]!.data).toMatchObject({ national_id: full.national_id, iqama_number: '2000000001', birth_date });
  });

  it('asks before a link of the app leaves what is not saved', async () => {
    const { user, db } = await openSteps();
    await user.type(screen.getByLabelText(/الاسم الأول \(عربي\)/), 'ريم');
    await user.click(screen.getByRole('link', { name: 'قائمة من لم يكتمل إدخالهم' }));
    const dialog = await screen.findByRole('dialog');
    expect(window.location.pathname).toBe(NEW);
    await user.click(within(dialog).getAllByRole('button', { name: 'ابقَ هنا' })[0]!);
    expect(screen.getByLabelText(/الاسم الأول \(عربي\)/)).toHaveValue('ريم');
    await user.click(screen.getByRole('link', { name: 'قائمة من لم يكتمل إدخالهم' }));
    await user.click(await screen.findByRole('button', { name: 'احفظ واخرج' }));
    await waitFor(() => expect(window.location.pathname).toBe('/people/employee-drafts'));
    expect(db.drafts.drafts[0]!.data.first_name_ar).toBe('ريم');
  });
});

describe("the browser's Back", () => {
  const LIST = '/people/employees?status=ACTIVE';
  /** The steps opened from a list, as a link would. */
  async function fromList() {
    window.history.replaceState(null, '', LIST);
    window.history.pushState(null, '', NEW);
    const made = setup();
    const view = renderScreen(
      <>
        <Where />
        <DraftRoutePage />
      </>,
      { client: made.client },
    );
    await screen.findByRole('navigation', { name: 'خطوات الإدخال' });
    return { ...made, ...view, name: () => screen.getByLabelText(/الاسم الأول \(عربي\)/) };
  }
  const here = () => `${window.location.pathname}${window.location.search}`;

  it('asks first and keeps what was typed; "leave" goes to where he came from', async () => {
    const { user, name, saves } = await fromList();
    await user.type(name(), 'ريم');
    act(() => window.history.back());
    const dialog = await screen.findByRole('dialog');
    expect(here()).toBe(NEW);
    await user.click(within(dialog).getAllByRole('button', { name: 'ابقَ هنا' })[0]!);
    expect(name()).toHaveValue('ريم');
    act(() => window.history.back());
    await user.click(await screen.findByRole('button', { name: 'اخرج بلا حفظ' }));
    await waitFor(() => expect(here()).toBe(LIST));
    expect(saves).toEqual([]);
  });

  it('saved, one press leaves, also after the address changed', async () => {
    const { user, name, db } = await fromList();
    await user.type(name(), 'ريم');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    await screen.findByText('حُفظ.');
    expect(here()).toBe(`/people/employee-drafts/${db.drafts.drafts[0]!.id}`);
    act(() => window.history.back());
    await waitFor(() => expect(here()).toBe(LIST));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('a link after saving leaves one entry of the draft behind, not two', async () => {
    const { user, name, db } = await fromList();
    await user.type(name(), 'ريم');
    await user.click(screen.getByRole('button', { name: 'احفظ' }));
    await screen.findByText('حُفظ.');
    await user.click(screen.getByRole('link', { name: 'قائمة من لم يكتمل إدخالهم' }));
    await waitFor(() => expect(here()).toBe('/people/employee-drafts'));
    act(() => window.history.back());
    await waitFor(() => expect(here()).toBe(`/people/employee-drafts/${db.drafts.drafts[0]!.id}`));
    act(() => window.history.back());
    await waitFor(() => expect(here()).toBe(LIST));
  });
});

describe('the list of unfinished people', () => {
  it('says who started, how long is left, what it means, and deletes after asking', async () => {
    const { db, client } = setup({ draft: full, days: 4 });
    db.drafts.drafts.push(newDraft(db, { step: 'person' }, { by: null }));
    const { user } = renderScreen(<DraftListPage />, { client });
    expect(await screen.findByRole('heading', { name: 'ريم النموذجي' })).toBeInTheDocument();
    expect(screen.getByText(`بدأه: ${db.employees[0]!.full_name_ar}`)).toBeInTheDocument();
    expect(screen.getByText('بدأه مستخدم ليس له ملف موظف')).toBeInTheDocument();
    expect(screen.getByText('بقيت 4 أيام')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'بلا اسم بعد' })).toBeInTheDocument();
    expect(screen.getByText(/بعد 30 يومًا من آخر حفظ/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حذف ريم النموذجي' }));
    expect(db.drafts.drafts).toHaveLength(2);
    await user.click(await screen.findByRole('button', { name: 'احذفه نهائيًا' }));
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'ريم النموذجي' })).toBeNull());
    expect(db.drafts.drafts).toHaveLength(1);
  });

  it('is closed to somebody without the right', async () => {
    const closed = http.get('*/v1/people/employee-drafts', () => errorBody(403, 'FORBIDDEN'));
    renderScreen(<DraftListPage />, { client: setup({ extra: [closed] }).client });
    await waitFor(() => expect(screen.queryByRole('list')).toBeNull());
    expect(await screen.findByRole('heading', { level: 2 })).toBeInTheDocument();
  });

  it('stands on the employee list only when there are any, and only for whoever may enter people', async () => {
    const { client } = setup({ draft: full });
    const first = renderScreen(<EmployeesPage />, { client });
    expect(await screen.findByRole('link', { name: 'شخص واحد لم يكتمل إدخاله' })).toHaveAttribute('href', '/people/employee-drafts');
    first.unmount();
    renderScreen(<EmployeesPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead]) });
    await screen.findByRole('table');
    expect(screen.queryByText(/لم يكتمل إدخاله/)).toBeNull();
  });
});

describe('the form in one go', () => {
  it('turns what is typed into an unfinished person', async () => {
    const { db, client } = setup();
    window.history.replaceState(null, '', '/people/employees/new');
    const { user } = renderScreen(<EmployeeFormPage />, { client });
    await user.type(await screen.findByLabelText(/الاسم الأول \(عربي\)/), 'ريم');
    await user.click(screen.getByRole('button', { name: 'احفظ وأكمل لاحقًا' }));
    await waitFor(() => expect(db.drafts.drafts).toHaveLength(1));
    expect(db.drafts.drafts[0]!.data).toMatchObject({ first_name_ar: 'ريم', contract: null });
    await waitFor(() => expect(window.location.pathname).toBe(`/people/employee-drafts/${db.drafts.drafts[0]!.id}`));
  });

  it('with nothing typed it opens the steps and saves nothing; a full list is explained', async () => {
    const full100 = http.post('*/v1/people/employee-drafts', () => errorBody(409, 'CONFLICT', [{ field: 'drafts', code: 'LIMIT_REACHED' }]));
    const { saves, client } = setup({ extra: [full100] });
    window.history.replaceState(null, '', '/people/employees/new');
    const { user } = renderScreen(<EmployeeFormPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'احفظ وأكمل لاحقًا' }));
    expect(window.location.pathname).toBe(NEW);
    expect(saves).toEqual([]);
    await user.type(screen.getByLabelText(/الاسم الأول \(عربي\)/), 'ريم');
    await user.click(screen.getByRole('button', { name: 'احفظ وأكمل لاحقًا' }));
    expect(await screen.findByText(/لديكم 100 شخص/)).toBeInTheDocument();
    expect(screen.getByLabelText(/الاسم الأول \(عربي\)/)).toHaveValue('ريم');
  });
});

describe('printing a summary of a file', () => {
  async function openPrint(codes: string[], extra: RequestHandler[] = []) {
    const saveBlob = vi.spyOn(letters, 'saveBlob').mockImplementation(() => undefined);
    const made = setup({ extra });
    const view = renderScreen(<EmployeeProfilePage id={employeeId(0)} />, { client: made.client, permissions: grantedPermissions(codes) });
    await view.user.click(await screen.findByRole('button', { name: 'طباعة ملخص' }));
    return { ...made, ...view, saveBlob, dialog: within(await screen.findByRole('dialog')) };
  }

  it('prints the chosen parts in the order of the paper; pay and numbers only when asked for', async () => {
    const { user, db, dialog, saveBlob } = await openPrint([PERMISSION.employeeRead, PERMISSION.personalRead]);
    expect(dialog.getByText(/تُسجَّل كل طباعة/)).toBeInTheDocument();
    expect(dialog.getByRole('checkbox', { name: 'الراتب والآيبان' })).not.toBeChecked();
    expect(dialog.getByRole('checkbox', { name: /أرقام الهوية/ })).not.toBeChecked();
    await user.click(dialog.getByRole('checkbox', { name: 'جهات الطوارئ' }));
    await user.click(dialog.getByRole('checkbox', { name: 'المؤهلات والرخص' }));
    await user.selectOptions(dialog.getByLabelText('لغة الورقة'), 'EN');
    await user.click(dialog.getByRole('button', { name: 'نزّل الملخص' }));
    expect(await screen.findByText('نُزّل الملخص، وسُجّلت طباعته.')).toBeInTheDocument();
    expect(db.drafts.prints).toEqual([
      { employee: employeeId(0), language: 'EN', parts: ['PERSONAL', 'JOB', 'CONTACT', 'CONTRACT', 'DOCUMENTS', 'EMERGENCY'] },
    ]);
    expect(saveBlob).toHaveBeenCalledWith('employee-summary-E1001.pdf', expect.anything());
  });

  it('shows a part without its right as closed, and says when the server refuses', async () => {
    const refuse = http.post('*/v1/people/employees/:id/summary/pdf', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }));
    const { user, dialog, saveBlob } = await openPrint([PERMISSION.employeeRead], [refuse]);
    expect(dialog.getAllByText('مغلق عليك')).toHaveLength(3);
    expect(dialog.getByRole('checkbox', { name: /عنوان السكن/ })).toBeDisabled();
    await user.click(dialog.getByRole('button', { name: 'نزّل الملخص' }));
    expect(await dialog.findByText(/فلم يُنزَّل شيء/)).toBeInTheDocument();
    expect(saveBlob).not.toHaveBeenCalled();
  });
});
