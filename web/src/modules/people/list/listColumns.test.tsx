import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import * as letters from '@/modules/letters/lettersModel';
import { columnsKey } from '../listModel';
import { card, heads, openList, recorder } from './listTestKit';

// T-0243 W2: columns offered by right (D9), the new cells, and the file of exactly the current view.
vi.setConfig({ testTimeout: 60_000 });

const READER = grantedPermissions(['people.employee.read', 'people.employee.write']);

beforeEach(() => {
  window.history.replaceState(null, '', '/people/employees');
  window.localStorage.clear();
  vi.restoreAllMocks();
});

const panelGroup = (name: string) => screen.queryByRole('group', { name });

describe('columns by right', () => {
  it('offers personal columns only with the personal right, identity ones only to a company-wide reader', async () => {
    const plain = await openList({ permissions: READER });
    await plain.user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    expect(panelGroup('بيانات شخصية')).toBeNull();
    expect(panelGroup('بيانات الهوية')).not.toBeNull();
    expect(screen.queryByRole('checkbox', { name: 'الجوال' })).toBeNull();
    expect(screen.getByText('عرض هذه الأعمدة يُسجَّل في سجل المراجعة.')).toBeInTheDocument();
    plain.unmount();

    const limited = await openList({ prepare: (db) => (db.list.limited = true) });
    await limited.user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    expect(panelGroup('بيانات شخصية')).not.toBeNull();
    expect(panelGroup('بيانات الهوية')).toBeNull();
  });

  it('shows the new columns with their values, asks only for the on-request ones, numbers left to right', async () => {
    const asked = recorder();
    const { user } = await openList({ extra: asked.handlers });
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    for (const name of ['بيانات الدفع', 'حساب المستخدم', 'نهاية فترة التجربة', 'الجوال', 'رقم الهوية / الإقامة']) {
      await user.click(screen.getByRole('checkbox', { name }));
    }
    await waitFor(() => expect(asked.lists.at(-1)!.get('columns')).toBe('MOBILE,ID_NUMBER'));
    const table = within(screen.getByRole('table'));
    expect(heads()).toEqual(expect.arrayContaining(['الجوالعمود محمي', 'رقم الهوية / الإقامةعمود محمي', 'بيانات الدفع']));
    expect(await table.findByText('0510000000')).toHaveAttribute('dir', 'ltr');
    expect(table.getByText('1100000000')).toHaveAttribute('dir', 'ltr');
    expect(table.getAllByText('غير مسجّلة')).toHaveLength(2);
    expect(table.getAllByText('لم يدخل أبدًا')).toHaveLength(1);
  });

  it('drops a remembered protected column once the right is gone, says so once, never gets a 403', async () => {
    window.localStorage.setItem(columnsKey(undefined), JSON.stringify({ columns: ['EMPLOYEE_CODE', 'MOBILE', 'BIRTH_DATE'] }));
    const asked = recorder();
    await openList({ permissions: READER, extra: asked.handlers });
    expect(await screen.findByText('أُخفي عمودان لأنهما يحتاجان صلاحية لا تملكها.')).toBeInTheDocument();
    expect(heads()).toEqual(['الموظف', 'الرقم الوظيفي']);
    expect(asked.lists.every((query) => !query.has('columns'))).toBe(true);
    expect(JSON.parse(window.localStorage.getItem(columnsKey(undefined))!)).toEqual({ columns: ['EMPLOYEE_CODE'] });
  });
});

describe('the file of the current view', () => {
  it('carries the same filters, order and columns as the screen', async () => {
    vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    const files: string[] = [];
    const { user } = await openList({
      extra: [
        http.get('*/v1/people/employees/xlsx', ({ request }) => {
          files.push(decodeURIComponent(new URL(request.url).search));
        }),
      ],
    });
    await screen.findByRole('group', { name: 'عدد الموظفين حسب الوضع' });
    await user.click(card('لم يدخلوا النظام أبدًا'));
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('checkbox', { name: 'الجوال' }));
    await user.click(screen.getByRole('button', { name: 'نزّل العرض الحالي (Excel)' }));
    expect(await screen.findByText('نُزّل الملف.')).toBeInTheDocument();
    expect(files).toEqual([
      '?employment_state=ACTIVE&user_account=NONE&sort=HIRE_DATE&descending=true&columns=NAME_AR,NAME_EN,EMPLOYEE_CODE,POSITION,ORG_UNIT,LEGAL_ENTITY,HIRE_DATE,EMPLOYMENT_STATES,MOBILE',
    ]);
  });
});
