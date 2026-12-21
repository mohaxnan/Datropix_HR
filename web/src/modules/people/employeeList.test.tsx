import { addDays } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import * as letters from '@/modules/letters/lettersModel';
import { renderScreen } from '@/test/fakeApi';
import { EmployeesPage } from './EmployeesPage';
import { DEFAULT_COLUMNS, columnsKey, filtersFromUrl, loadColumns, rangeProblem, saveColumns } from './listModel';

// The employee list as each person wants it (T-0210): filters, columns, the same as a file.
vi.setConfig({ testTimeout: 30_000 });

const XLSX = '*/v1/people/employees/xlsx';

async function open({ extra = [], locale = 'ar' }: { extra?: RequestHandler[]; locale?: 'ar' | 'en' } = {}) {
  const db = createPeopleDb({ count: 12 });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  const view = renderScreen(<EmployeesPage />, { client, locale });
  await screen.findByRole('table');
  return { db, ...view };
}

const codes = () => within(screen.getByRole('table')).queryAllByText(/^E\d{4}$/).map((cell) => cell.textContent);
const heads = () => within(screen.getByRole('table')).getAllByRole('columnheader').map((cell) => cell.textContent);

beforeEach(() => {
  window.history.replaceState(null, '', '/people/employees');
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe('whom the list shows', () => {
  it('filters by position, manager, place, nationality; the address keeps them, the next visit does not', async () => {
    const { user, unmount } = await open();
    expect(screen.queryByLabelText('الجنسية')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    await user.selectOptions(screen.getByLabelText('الجنسية'), 'EGY');
    await waitFor(() => expect(codes()).toEqual(['E1003', 'E1006', 'E1009', 'E1012']));
    await screen.findByRole('option', { name: /E1001/ });
    await user.selectOptions(screen.getByLabelText('المدير المباشر'), employeeId(0));
    await waitFor(() => expect(window.location.search).toBe(`?manager_id=${employeeId(0)}&nationality=EGY`));
    const button = screen.getByRole('button', { name: 'تصفية أخرى (2)' });
    await user.click(button);
    // Closed, but the number still says that something is filtered.
    expect(screen.queryByLabelText('الجنسية')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'مسح التصفية' }));
    await waitFor(() => expect(codes()).toHaveLength(12));
    unmount();

    window.history.replaceState(null, '', '/people/employees?nationality=EGY');
    const linked = await open();
    expect(codes()).toHaveLength(4);
    expect(screen.getByLabelText('الجنسية')).toHaveValue('EGY');
    linked.unmount();
    window.history.replaceState(null, '', '/people/employees');
    await open();
    expect(codes()).toHaveLength(12);
  });

  it('asks for contracts that end between two days only when the days make sense', async () => {
    const asked: string[] = [];
    const spy = http.get('*/v1/people/employees', ({ request }) => {
      const query = new URL(request.url).searchParams;
      if (query.get('contract_end_from') || query.get('contract_end_to')) asked.push(`${query.get('contract_end_from')}..${query.get('contract_end_to')}`);
      return undefined;
    });
    const { user, db } = await open({ extra: [spy] });
    const end = db.contracts.get(employeeId(2))![0]!.end_date!;
    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    const range = within(screen.getByRole('group', { name: 'نهاية العقد' }));
    fireEvent.change(range.getByLabelText('من'), { target: { value: '0002-01-01' } });
    fireEvent.change(range.getByLabelText('من'), { target: { value: end } });
    await waitFor(() => expect(asked).toEqual([`${end}..null`]));
    fireEvent.change(range.getByLabelText('إلى'), { target: { value: addDays(end, -1) } });
    expect(range.getByText('هذا اليوم قبل يوم البداية.')).toBeInTheDocument();
    fireEvent.change(range.getByLabelText('إلى'), { target: { value: end } });
    await waitFor(() => expect(codes()).toEqual(['E1003']));
    expect(asked).toEqual([`${end}..null`, `${end}..${end}`]);
  });

  it('names a manager from a link who is not in the list of active people', async () => {
    window.history.replaceState(null, '', `/people/employees?manager_id=${employeeId(5)}`);
    const db = createPeopleDb({ count: 12 });
    db.employees[1]!.manager_id = employeeId(5);
    renderScreen(<EmployeesPage />, { client: createMockApiClient(createPeopleHandlers(db)) });
    expect(await screen.findByRole('option', { name: /E1006/ })).toBeInTheDocument();
    expect(screen.getByLabelText('المدير المباشر')).toHaveValue(employeeId(5));
    await waitFor(() => expect(codes()).toEqual(['E1002']));
  });

  it('reads the address carefully', () => {
    expect(filtersFromUrl('?status=GONE&org_unit_id=x&nationality=sau&contract_end_from=2026-02-30&q=ali')).toMatchObject({
      status: '',
      org_unit_id: '',
      nationality: '',
      contract_end_from: '',
      q: 'ali',
    });
    expect(filtersFromUrl('?contract_end_from=2026-03-02&contract_end_to=2026-03-01')).toMatchObject({ contract_end_from: '', contract_end_to: '' });
    expect(rangeProblem('2026-03-01', '')).toBeNull();
    expect(rangeProblem('0020-03-01', '')).toBe('typing');
  });
});

describe('which columns', () => {
  it('shows, hides and moves columns and finds them again; only their codes are kept', async () => {
    const { user, unmount } = await open();
    expect(heads()).toEqual(['الموظف', 'الرقم الوظيفي', 'المسمى الوظيفي', 'الإدارة', 'الكيان', 'تاريخ المباشرة', 'الوضع الوظيفي']);
    await user.type(screen.getByRole('searchbox', { name: 'بحث' }), 'E10{Enter}');
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('checkbox', { name: 'مكان العمل' }));
    expect(screen.getByRole('checkbox', { name: 'مكان العمل' })).toHaveFocus();
    await user.click(screen.getByRole('checkbox', { name: 'الكيان' }));
    await user.click(screen.getByRole('button', { name: 'قدّم عمود الوضع الوظيفي' }));
    const chosen = ['الموظف', 'الرقم الوظيفي', 'المسمى الوظيفي', 'الإدارة', 'مكان العمل', 'الوضع الوظيفي', 'تاريخ المباشرة'];
    expect(heads()).toEqual(chosen);
    expect(within(screen.getByRole('table')).getAllByText('المقر الرئيسي').length).toBeGreaterThan(0);
    expect(JSON.parse(window.localStorage.getItem(columnsKey(undefined))!)).toEqual({
      columns: ['EMPLOYEE_CODE', 'POSITION', 'ORG_UNIT', 'WORK_LOCATION', 'EMPLOYMENT_STATES', 'HIRE_DATE'],
    });
    unmount();
    window.history.replaceState(null, '', '/people/employees');
    const again = await open();
    expect(heads()).toEqual(chosen);
    await again.user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await again.user.click(screen.getByRole('button', { name: 'أعد الجدول الأصلي' }));
    expect(heads()).toHaveLength(7);
  });

  it('keeps the choice of two people at one computer apart, and survives a broken store', () => {
    saveColumns('a', ['STATUS']);
    expect(loadColumns('a')).toEqual(['STATUS']);
    expect(loadColumns('b')).toEqual(DEFAULT_COLUMNS);
    window.localStorage.setItem(columnsKey('b'), '{"columns":["STATUS","STATUS","SALARY"]}');
    expect(loadColumns('b')).toEqual(['STATUS']);
    window.localStorage.setItem(columnsKey('b'), 'x');
    expect(loadColumns('b')).toEqual(DEFAULT_COLUMNS);
  });
});

describe('the same list as a file', () => {
  it('sends the filters and the columns in their order, and says that the file came', async () => {
    const save = vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    const asked: string[] = [];
    const { user, db } = await open({
      extra: [
        http.get(XLSX, ({ request }) => {
          asked.push(decodeURIComponent(new URL(request.url).search));
        }),
      ],
    });
    await user.selectOptions(screen.getByLabelText('الوضع الوظيفي'), 'TERMINATED');
    await waitFor(() => expect(codes()).toEqual(['E1006', 'E1012']));
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('button', { name: 'أخّر عمود الرقم الوظيفي' }));
    await user.click(screen.getByRole('button', { name: 'نزّل العرض الحالي (Excel)' }));
    expect(await screen.findByText('نُزّل الملف.')).toBeInTheDocument();
    expect(asked).toEqual(['?employment_state=TERMINATED&columns=NAME_AR,NAME_EN,POSITION,EMPLOYEE_CODE,ORG_UNIT,LEGAL_ENTITY,HIRE_DATE,EMPLOYMENT_STATES']);
    expect(save).toHaveBeenCalledWith(`employees-${db.today}.xlsx`, expect.any(Blob));
    // Another list: the message was about the last one.
    await user.click(screen.getByRole('button', { name: 'أخّر عمود الرقم الوظيفي' }));
    expect(screen.queryByText('نُزّل الملف.')).toBeNull();
  });

  it('says what to do when the list is too long, and when there is no answer', async () => {
    const save = vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    let calls = 0;
    const { user } = await open({
      extra: [
        http.get(XLSX, () =>
          ++calls === 1
            ? HttpResponse.json(
                { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'columns', code: 'TOO_MANY_ROWS' }] } },
                { status: 400 },
              )
            : HttpResponse.error(),
        ),
      ],
    });
    const button = screen.getByRole('button', { name: 'نزّل العرض الحالي (Excel)' });
    await user.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('أكبر من 10,000 موظف');
    await user.click(button);
    await waitFor(() => expect(screen.getByRole('alert')).not.toHaveTextContent('10,000'));
    expect(save).not.toHaveBeenCalled();
    expect(button).toHaveFocus();
  });
});
