import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { fieldId, setValue } from '@/mocks/customFieldsMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import * as letters from '@/modules/letters/lettersModel';
import { renderScreen } from '@/test/fakeApi';
import { TYPED_NUMBERS } from '@/test/typedNumbers';
import { EmployeesPage } from '../EmployeesPage';
import { filtersFromUrl } from '../listModel';
import { EmployeeFieldsTab } from './EmployeeFieldsTab';
import { FieldsPage } from './FieldsPage';
import {
  type CustomField,
  type EmployeeCustomField,
  conditionsFromText,
  movePlan,
  readCondition,
  readDraft,
  readNumber,
  refusedListFields,
  valuesPlan,
} from './fieldsModel';

// The company's own employee fields (T-0238): settings, the file, the list.
vi.setConfig({ testTimeout: 30_000 });

const FILE = [PERMISSION.employeeRead, PERMISSION.employeeWrite];
const HR = grantedPermissions([...FILE, PERMISSION.personalRead, PERMISSION.personalWrite]);
const FILE_ONLY = grantedPermissions(FILE);
const SIZE = fieldId(1);
const HOUSING = fieldId(2);
const YEARS = fieldId(3);

function setup(count = 6) {
  const db = createPeopleDb({ count });
  return { db, client: createMockApiClient(createPeopleHandlers(db)) };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.restoreAllMocks();
});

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

describe('the rules', () => {
  it.each(TYPED_NUMBERS)('a number typed as %s is read right or refused, in the file and in a condition', (typed, number) => {
    const wrong = { ok: false, error: 'fields.error.number' };
    expect(readDraft({ field_type: 'NUMBER', options: [] }, typed)).toEqual(number === null ? wrong : { ok: true, value: { number } });
    const years = field({ id: YEARS, field_type: 'NUMBER' });
    const read = readCondition({ key: 'k', field_id: YEARS, text: '', option_ids: [], yes: '', test: 'BETWEEN', from: typed, to: '' }, years);
    expect(read).toEqual(number === null ? wrong : { ok: true, condition: { field_id: YEARS, test: 'BETWEEN', number_from: number, number_to: null } });
  });

  it('reads numbers as the decimal text of the contract, Arabic digits too', () => {
    expect(readNumber('١٢٫٥')).toBe('12.5');
    expect(readNumber(' -7 ')).toBe('-7');
    expect(readNumber('1.2345')).toBeNull();
    expect(readNumber('1e3')).toBeNull();
    expect(readNumber('1234567890123')).toBeNull();
  });

  it('moves one field into a free place, or swaps it with its neighbour', () => {
    const [a, b, c] = [field({ id: 'a', position: 1 }), field({ id: 'b', position: 5 }), field({ id: 'c', position: 6 })];
    expect(movePlan([a, b, c], 'a', 1)).toEqual([{ field: a, position: 5 }, { field: b, position: 1 }]);
    expect(movePlan([a, b, c], 'c', -1)).toEqual([{ field: c, position: 3 }]);
    expect(movePlan([a, b, c], 'a', -1)).toEqual([]);
    const [d, e] = [field({ id: 'd', position: 4 }), field({ id: 'e', position: 4 })];
    expect(movePlan([d, e], 'e', -1)).toEqual([{ field: e, position: 2 }]);
  });

  it('sends only what changed, with the version read (0 = never set), and never empties a required field', () => {
    const item = (part: Partial<EmployeeCustomField>): EmployeeCustomField => ({
      field_id: 'f',
      field_type: 'NUMBER',
      category: 'JOB',
      label_ar: 'س',
      label_en: 'x',
      required: false,
      position: 1,
      options: [],
      value: null,
      version: 0,
      ...part,
    });
    const set = item({ field_id: 'n', value: { number: '5.0' }, version: 3 });
    const empty = item({ field_id: 'e' });
    const needed = item({ field_id: 'r', required: true, value: { number: '1' }, version: 2 });
    expect(valuesPlan([set, empty, needed], { n: '5.0', e: '٧', r: '1' })).toEqual({
      values: [{ field_id: 'e', value: { number: '7' }, expected_version: 0 }],
      errors: {},
    });
    expect(valuesPlan([needed], { r: '' }).errors).toEqual({ r: 'fields.error.required' });
    expect(valuesPlan([set], { n: '1.23456' }).errors).toEqual({ n: 'fields.error.number' });
  });

  it('asks a condition only when it is whole, and keeps only well-formed ones from an address', () => {
    const years = field({ id: YEARS, field_type: 'NUMBER' });
    const base = { key: 'k', field_id: YEARS, text: '', option_ids: [], yes: '' as const };
    expect(readCondition({ ...base, test: 'BETWEEN', from: '', to: '' }, years)).toEqual({ ok: false, error: 'fields.error.rangeEmpty' });
    expect(readCondition({ ...base, test: 'BETWEEN', from: '9', to: '3' }, years)).toEqual({ ok: false, error: 'fields.error.reversed' });
    expect(readCondition({ ...base, test: 'BETWEEN', from: '٣', to: '' }, years)).toEqual({
      ok: true,
      condition: { field_id: YEARS, test: 'BETWEEN', number_from: '3', number_to: null },
    });
    expect(readCondition({ ...base, test: 'CONTAINS', from: '', to: '' }, undefined)).toEqual({ ok: false, error: 'fields.error.gone' });
    expect(conditionsFromText(`[{"field_id":"${YEARS}","test":"SET"},{"field_id":"x","test":"SET"},{"field_id":"${YEARS}","test":"LIKE"}]`)).toEqual([
      { field_id: YEARS, test: 'SET' },
    ]);
    expect(conditionsFromText('nope')).toEqual([]);
    expect(filtersFromUrl('?custom_filters=%5B1%5D').custom_filters).toBe('');
    expect(refusedListFields({ kind: 'denied', details: [] }, true)).toBe('personal');
    expect(refusedListFields({ kind: 'denied', details: [] }, false)).toBeNull();
    expect(refusedListFields({ kind: 'error', details: [{ field: 'custom_filters[0].field_id', code: 'NOT_FOUND' }] }, true)).toBe('field');
  });
});

describe('settings: the company defines its fields', () => {
  it('adds a choice field; personal data is closed without the personal right', async () => {
    const { db, client } = setup();
    db.customFields.personalRead = false;
    db.customFields.personalWrite = false;
    const { user } = renderScreen(<FieldsPage />, { client, permissions: FILE_ONLY });
    const list = await screen.findByRole('list', { name: 'الحقول بترتيب ظهورها في الملف' });
    // A personal field: no count for a reader without the personal right (not "0"), and no actions.
    const housing = within(list).getByRole('heading', { name: 'يحتاج سكنًا' }).closest('li')!;
    expect(within(housing).queryByText(/الموظفون الذين لديهم قيمة/)).toBeNull();
    expect(within(housing).getByText('حقل بيانات شخصية: تغييره يحتاج صلاحية تعديل البيانات الشخصية.')).toBeInTheDocument();
    expect(within(housing).queryByRole('button', { name: /تعديل/ })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'إضافة حقل' }));
    const dialog = await screen.findByRole('dialog', { name: 'إضافة حقل' });
    expect(within(dialog).getByRole('radio', { name: /بيانات شخصية/ })).toBeDisabled();
    expect(within(dialog).getByText('إنشاء حقل شخصي يحتاج صلاحية تعديل البيانات الشخصية.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/اسم الحقل بالعربية/), 'مقاس الزي');
    await user.type(within(dialog).getByLabelText(/اسم الحقل بالإنجليزية/), 'Shoe size');
    await user.selectOptions(within(dialog).getByLabelText(/نوع القيمة/), 'MULTI_CHOICE');
    await user.type(within(dialog).getByLabelText('الخيار 1 بالعربية'), '٤٢');
    await user.type(within(dialog).getByLabelText('الخيار 1 بالإنجليزية'), '42');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(within(dialog).getByText('يوجد حقل آخر بهذا الاسم.')).toBeInTheDocument();
    expect(within(dialog).getByText('اكتب اسم الخيار بالعربية والإنجليزية.')).toBeInTheDocument();

    await user.clear(within(dialog).getByLabelText(/اسم الحقل بالعربية/));
    await user.type(within(dialog).getByLabelText(/اسم الحقل بالعربية/), 'مقاس الحذاء');
    await user.click(within(dialog).getByRole('button', { name: 'احذف الخيار 2' }));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('أُضيف الحقل.')).toBeInTheDocument();
    const added = db.customFields.fields.at(-1)!;
    expect(added).toMatchObject({ field_type: 'MULTI_CHOICE', category: 'JOB', label_en: 'Shoe size', position: 4 });
    expect(added.options).toEqual([{ id: expect.any(String), label_ar: '٤٢', label_en: '42' }]);
  });

  it('keeps type, kind and the ids of choices; a held choice is not removed', async () => {
    const { db, client } = setup();
    const { user } = renderScreen(<FieldsPage />, { client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'تعديل مقاس الزي' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل حقل «مقاس الزي»' });
    expect(within(dialog).queryByLabelText(/نوع القيمة/)).toBeNull();
    expect(within(dialog).getByText(/لا يتغير نوع القيمة بعد إنشاء الحقل/)).toBeInTheDocument();
    expect(within(dialog).getByText(/لا يتغير نوع البيانات بعد إنشاء الحقل/)).toBeInTheDocument();
    // «وسط» (2) is held by an employee: leaving it out is refused, and nothing changes.
    await user.click(within(dialog).getByRole('button', { name: 'احذف الخيار 2' }));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText(/أحد الخيارات التي حذفتها اختاره موظف/)).toBeInTheDocument();
    expect(db.customFields.fields[0]!.options).toHaveLength(3);

    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await user.click(screen.getByRole('button', { name: 'تعديل مقاس الزي' }));
    const again = await screen.findByRole('dialog', { name: 'تعديل حقل «مقاس الزي»' });
    const small = within(again).getByLabelText('الخيار 1 بالعربية');
    await user.clear(small);
    await user.type(small, 'صغير جدًا');
    await user.click(within(again).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ الحقل.')).toBeInTheDocument();
    expect(db.customFields.fields[0]!.options[0]).toEqual({ id: 'opt-s', label_ar: 'صغير جدًا', label_en: 'Small' });
    expect(db.customFields.fields[0]!.version).toBe(2);
  });

  it('orders, removes (a field with values is archived), restores, and says when someone else was faster', async () => {
    const { db, client } = setup();
    const { user } = renderScreen(<FieldsPage />, { client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'أخّر حقل مقاس الزي' }));
    expect(await screen.findByText('تغيّر ترتيب الحقول.')).toBeInTheDocument();
    const names = () => within(screen.getByRole('list', { name: /بترتيب ظهورها/ })).getAllByRole('heading').map((h) => h.textContent);
    await waitFor(() => expect(names()).toEqual(['يحتاج سكنًا', 'مقاس الزي', 'سنوات الخبرة']));

    await user.click(screen.getByRole('button', { name: 'إزالة مقاس الزي' }));
    const remove = await screen.findByRole('dialog', { name: 'إزالة حقل «مقاس الزي»' });
    expect(within(remove).getByText(/لدى 2 من الموظفين قيمة فيه، فلن يُحذف/)).toBeInTheDocument();
    await user.click(within(remove).getByRole('button', { name: 'إزالة' }));
    expect(await screen.findByText('أُرشف الحقل، وقيمه محفوظة.')).toBeInTheDocument();
    const archived = await screen.findByRole('heading', { name: 'حقول مؤرشفة' });
    const section = archived.closest('section')!;
    await user.click(within(section).getByRole('button', { name: 'إعادة مقاس الزي' }));
    expect(await screen.findByText('أُعيد الحقل، ويظهر من جديد.')).toBeInTheDocument();
    expect(db.customFields.fields[0]!.archived).toBe(false);

    // Nobody holds «سنوات الخبرة»: it is deleted. Someone changed it meanwhile: the page says so and shows the latest.
    db.customFields.fields[2]!.version = 7;
    await user.click(screen.getByRole('button', { name: 'إزالة سنوات الخبرة' }));
    const second = await screen.findByRole('dialog', { name: 'إزالة حقل «سنوات الخبرة»' });
    expect(within(second).getByText('لا قيمة لأي موظف في هذا الحقل، فسيُحذف نهائيًا.')).toBeInTheDocument();
    await user.click(within(second).getByRole('button', { name: 'إزالة' }));
    expect(await screen.findByText(/غيّر شخص آخر هذه الحقول/)).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'إزالة سنوات الخبرة' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إزالة' }));
    expect(await screen.findByText('حُذف الحقل.')).toBeInTheDocument();
    expect(db.customFields.fields.map((one) => one.id)).toEqual([SIZE, HOUSING]);
  });
});

describe('the employee file', () => {
  it('shows the values, what is missing, and saves only what changed', async () => {
    const { db } = setup();
    const asked: unknown[] = [];
    // Records the body the page sends, then lets the mock answer.
    const spy = http.put('*/v1/people/employees/:id/custom-fields', async ({ request }) => {
      asked.push(await request.clone().json());
      return undefined;
    });
    const spied = createMockApiClient([spy, ...createPeopleHandlers(db)]);
    const { user } = renderScreen(<EmployeeFieldsTab employeeId={employeeId(0)} />, { client: spied, permissions: HR });
    expect(await screen.findByText('وسط')).toBeInTheDocument();
    expect(screen.getByText('نعم')).toBeInTheDocument();
    expect(screen.getByText('حقول مطلوبة لم تُعبأ: سنوات الخبرة')).toBeInTheDocument();
    expect(screen.getByText('فتحك للبيانات الشخصية هنا يُسجَّل في سجل التدقيق.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'تعديل البيانات الإضافية' }));
    const dialog = await screen.findByRole('dialog', { name: 'تعديل البيانات الإضافية' });
    await user.type(within(dialog).getByLabelText(/سنوات الخبرة/), '٣٫٥');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظت البيانات.')).toBeInTheDocument();
    expect(asked).toEqual([{ values: [{ field_id: YEARS, value: { number: '3.5' }, expected_version: 0 }] }]);
    expect(screen.getByText('3.5')).toBeInTheDocument();
    expect(screen.queryByText(/حقول مطلوبة لم تُعبأ/)).toBeNull();

    // A required field cannot become empty again.
    await user.click(screen.getByRole('button', { name: 'تعديل البيانات الإضافية' }));
    const again = await screen.findByRole('dialog');
    await user.clear(within(again).getByLabelText(/سنوات الخبرة/));
    await user.click(within(again).getByRole('button', { name: 'حفظ' }));
    expect(within(again).getByText('هذا الحقل مطلوب، فلا يُترك فارغًا.')).toBeInTheDocument();
    expect(asked).toHaveLength(1);
  });

  it('reloads when someone else saved in between', async () => {
    const { db, client } = setup();
    const { user } = renderScreen(<EmployeeFieldsTab employeeId={employeeId(0)} />, { client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'تعديل البيانات الإضافية' }));
    const dialog = await screen.findByRole('dialog');
    setValue(db.customFields, employeeId(0), SIZE, { option_ids: ['opt-s'] });
    await user.selectOptions(within(dialog).getByLabelText('مقاس الزي'), 'opt-l');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('غيّر شخص آخر هذه البيانات بعد أن فتحتها');
    expect(await screen.findByText('صغير')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows personal fields only to a reader with the personal right', async () => {
    const { db, client } = setup();
    db.customFields.personalRead = false;
    db.customFields.personalWrite = false;
    const { user } = renderScreen(<EmployeeFieldsTab employeeId={employeeId(0)} />, { client, permissions: FILE_ONLY });
    expect(await screen.findByText('وسط')).toBeInTheDocument();
    expect(screen.queryByText('يحتاج سكنًا')).toBeNull();
    expect(screen.getByText('الحقول الشخصية لا تظهر إلا لمن لديه صلاحية البيانات الشخصية.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تعديل البيانات الإضافية' }));
    expect(within(await screen.findByRole('dialog')).queryByText('بيانات شخصية')).toBeNull();
  });

  it('says when the company has no fields', async () => {
    const { db, client } = setup();
    db.customFields.fields = [];
    renderScreen(<EmployeeFieldsTab employeeId={employeeId(0)} />, { client, permissions: HR });
    expect(await screen.findByText('لم تعرّف الشركة حقولًا إضافية بعد.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'تعريف الحقول' })).toHaveAttribute('href', '/people/fields');
    expect(screen.queryByRole('button', { name: 'تعديل البيانات الإضافية' })).toBeNull();
  });
});

describe('the employee list', () => {
  const codes = () => within(screen.getByRole('table')).queryAllByText(/^E\d{4}$/).map((cell) => cell.textContent);

  it('shows a field as a column, filters by it, and the file asks the same', async () => {
    window.history.replaceState(null, '', '/people/employees');
    const save = vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    const files: string[] = [];
    const { db } = setup();
    const client = createMockApiClient([
      http.get('*/v1/people/employees/xlsx', ({ request }) => {
        files.push(decodeURIComponent(new URL(request.url).search));
      }),
      ...createPeopleHandlers(db),
    ]);
    const { user } = renderScreen(<EmployeesPage />, { client, permissions: HR });
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    const group = await screen.findByRole('group', { name: 'الحقول الإضافية' });
    await user.click(within(group).getByRole('checkbox', { name: 'مقاس الزي' }));
    expect(await within(screen.getByRole('table')).findByText('وسط')).toBeInTheDocument();
    expect(screen.getByText(/أعمدة الحقول الإضافية تأتي في آخر الملف/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    await user.selectOptions(screen.getByLabelText('إضافة شرط على'), SIZE);
    await user.click(screen.getByRole('button', { name: 'طبّق الشروط' }));
    expect(screen.getByRole('alert')).toHaveTextContent('اختر قيمة.');
    const values = screen.getByRole('group', { name: 'قيمة مقاس الزي' });
    await user.click(within(values).getByRole('checkbox', { name: 'كبير' }));
    await user.click(screen.getByRole('button', { name: 'طبّق الشروط' }));
    await waitFor(() => expect(codes()).toEqual(['E1002']));
    const filter = `[{"field_id":"${SIZE}","test":"ANY_OF","option_ids":["opt-l"]}]`;
    expect(new URLSearchParams(window.location.search).get('custom_filters')).toBe(filter);
    expect(screen.getByRole('button', { name: 'تصفية أخرى (1)' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'نزّل العرض الحالي (Excel)' }));
    expect(await screen.findByText('نُزّل الملف.')).toBeInTheDocument();
    expect(files).toEqual([`?custom_filters=${filter}&custom_columns=${SIZE}&columns=NAME_AR,NAME_EN,EMPLOYEE_CODE,POSITION,ORG_UNIT,LEGAL_ENTITY,HIRE_DATE,EMPLOYMENT_STATES`]);
    expect(save).toHaveBeenCalled();
  });

  it('says why a condition on a personal field is refused, and takes it away', async () => {
    const filter = JSON.stringify([{ field_id: HOUSING, test: 'IS', yes: true }]);
    window.history.replaceState(null, '', `/people/employees?custom_filters=${encodeURIComponent(filter)}`);
    const { db, client } = setup();
    db.customFields.personalRead = false;
    const { user } = renderScreen(<EmployeesPage />, { client, permissions: FILE_ONLY });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('فيها شرط أو عمود على حقل بيانات شخصية، ولا تملك صلاحية البيانات الشخصية');
    await user.click(within(alert).getByRole('button', { name: 'أزل شروط الحقول الإضافية وأعمدتها' }));
    await waitFor(() => expect(codes()).toHaveLength(6));
    expect(window.location.search).toBe('');
    // A field closed to the reader is never offered (the panel stayed open: the link had a condition).
    expect(within(screen.getByLabelText('إضافة شرط على')).queryByRole('option', { name: 'يحتاج سكنًا' })).toBeNull();
  });

  it('answers an old field in a link with the reason, not an empty list', async () => {
    const filter = JSON.stringify([{ field_id: fieldId(77), test: 'SET' }]);
    window.history.replaceState(null, '', `/people/employees?custom_filters=${encodeURIComponent(filter)}`);
    const { client } = setup();
    renderScreen(<EmployeesPage />, { client, permissions: HR });
    expect(await screen.findByRole('alert')).toHaveTextContent('على حقل أُرشف أو حُذف');
  });
});
