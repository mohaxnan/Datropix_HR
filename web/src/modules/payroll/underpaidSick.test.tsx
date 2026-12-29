import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSickReviewHandlers } from '@/mocks/sickReviewMock';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunsPage } from './PayrollRunsPage';
import { PAYROLL_PATHS } from './paths';
import { UnderpaidSickPage } from './UnderpaidSickLeave';

// Locked payslips that took too much for a sick leave (T-0228): a list, nothing is paid by it.
vi.setConfig({ testTimeout: 30_000 });

const READER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]);

function setup(count = 2) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  db.runs[0]!.status = 'LOCKED';
  const client = createMockApiClient([...createSickReviewHandlers(db, count), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.findLast((one) => one.status === 'LOCKED')!;
  return { client, db, run, people };
}

describe('sick leave deductions to check', () => {
  it('names employee, month, amounts and why, says what comes next, and leads to the payslip', async () => {
    const { client, db, run, people } = setup();
    renderScreen(<UnderpaidSickPage />, { client, permissions: READER });
    const rows = await screen.findAllByRole('listitem');
    expect(rows).toHaveLength(2);
    const first = people.employees.find((one) => one.id === db.payslips.get(run.id)![0]!.employee_id)!;
    const row = within(rows[0]!);
    expect(row.getByRole('heading')).toHaveTextContent(first.full_name_ar);
    expect(row.getByText('الفرق للموظف')).toBeInTheDocument();
    expect(row.getByText('بعد التصحيح يُصرف الفرق في مسير قادم.')).toBeInTheDocument();
    expect(within(rows[1]!).getByText(/يُسوّى الفرق في مخالصته النهائية/)).toBeInTheDocument();
    // A reader opens the payslip; only who may correct it is led to the correction.
    expect(row.getByRole('link')).toHaveAttribute('href', PAYROLL_PATHS.payslip(run.id, first.id));
    expect(screen.getByText(/سنة تبدأ من أول يوم مرضي/)).toBeInTheDocument();
    expect(screen.getByText(/ولا يُصرف شيء من نفسه/)).toBeInTheDocument();
    expect(screen.getByText('2,000.00')).toBeInTheDocument();
  });

  it('leads whoever may correct a payslip straight to the correction', async () => {
    const { client, run, db } = setup();
    renderScreen(<UnderpaidSickPage />, { client, permissions: grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]) });
    const employee = db.payslips.get(run.id)![0]!.employee_id;
    const links = await screen.findAllByRole('link', { name: /^صحّح القسيمة/ });
    expect(links[0]).toHaveAttribute('href', PAYROLL_PATHS.correct(run.id, employee));
  });

  it('stands on the payroll page only while there is something to check', async () => {
    const some = renderScreen(<PayrollRunsPage />, { client: setup().client, permissions: READER });
    expect(await screen.findByRole('link', { name: 'قسيمتان مقفلتان خصمتا للإجازة المرضية أكثر مما يُحسب الآن' })).toHaveAttribute('href', PAYROLL_PATHS.underpaidSick);
    some.unmount();
    renderScreen(<PayrollRunsPage />, { client: setup(0).client, permissions: READER });
    await screen.findByRole('region', { name: /^الجدول الزمني/ });
    expect(screen.queryByText(/للإجازة المرضية/)).toBeNull();
  });

  it('says so when nothing is left, and when the list cannot be read', async () => {
    const empty = renderScreen(<UnderpaidSickPage />, { client: setup(0).client, permissions: READER });
    expect(await screen.findByText('لا توجد قسائم للمراجعة')).toBeInTheDocument();
    empty.unmount();
    const down = http.get('*/v1/payroll/underpaid-sick-leave', () =>
      HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: null, details: [] } }, { status: 503 }),
    );
    renderScreen(<UnderpaidSickPage />, { client: createMockApiClient([down]), permissions: READER });
    expect(await screen.findByRole('button', { name: /حاول|إعادة/ })).toBeInTheDocument();
  });
});
