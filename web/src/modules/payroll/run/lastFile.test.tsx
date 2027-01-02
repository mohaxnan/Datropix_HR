import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_FILE_HEADER } from '@/mocks/entryFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { payrollApi } from '../payrollApi';
import { closePanel, openUpload } from './runPageTestKit';

// The strip of the last uploaded file above the table, and its details (T-0280 S5).
vi.setConfig({ testTimeout: 30_000 });

const READER = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = [...READER, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts];
const STRIP = { name: 'آخر ملف مرفوع' };

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
});

function setup({ extra = [], rights = HR, calculated = true, locale = 'ar' }: { extra?: RequestHandler[]; rights?: string[]; calculated?: boolean; locale?: 'ar' | 'en' } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  const text = (...rows: string[]) => [MOCK_FILE_HEADER, ...rows].join('\n');
  /** One good row, and two that are refused. */
  const mixed = text(`${paid[0]!.employee_code},,إضافة,مكافأة نجاح,500,,`, `${paid[1]!.employee_code.toLowerCase()},,إضافة,مكافأة نجاح,,,`, ',,إضافة,مكافأة نجاح,10,,');
  const save = async (content: string) => {
    const buffer = new TextEncoder().encode(content).buffer as ArrayBuffer;
    const { data } = await payrollApi.checkEntryFile(client, run.id, buffer);
    await payrollApi.saveEntryFile(client, run.id, data!.check!, buffer);
  };
  const start = async () => {
    if (calculated) await payrollApi.calculate(client, run.id);
    return renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: grantedPermissions(rights as Parameters<typeof grantedPermissions>[0]), locale });
  };
  return { db, run, paid, mixed, text, save, start };
}
const details = async (user: Awaited<ReturnType<ReturnType<typeof setup>['start']>>['user']) => {
  await user.click(within(await screen.findByRole('region', STRIP)).getByRole('button', { name: 'عرض التفاصيل' }));
  return within(await screen.findByRole('dialog', STRIP));
};

it('has no strip before the first file, and shows it once one is saved, in both views', async () => {
  const api = setup();
  const { user } = await api.start();
  await screen.findByRole('searchbox');
  expect(screen.queryByRole('region', STRIP)).toBeNull();
  await openUpload(user);
  const dialog = within(screen.getByRole('dialog'));
  expect(dialog.queryByText(/بنود مقبولة في آخر ملف/)).toBeNull();
  await user.upload(screen.getByRole('dialog').querySelector<HTMLInputElement>('input[type="file"]')!, new File([api.mixed], 'items.xlsx'));
  await user.click(await dialog.findByRole('button', { name: 'احفظ الصف الجاهز' }));
  await dialog.findByText('حُفظ بند واحد في المسير.');
  await closePanel(user);
  const strip = await screen.findByRole('region', STRIP);
  expect(strip).toHaveTextContent(/مقبول 1.*مرفوض 2/);
  await user.click(screen.getByRole('switch', { name: 'جدول الرواتب الجديد' }));
  expect(screen.getByRole('region', STRIP)).toBeVisible();
  await openUpload(user);
  expect(within(screen.getByRole('dialog')).getByText(/بنود مقبولة في آخر ملف/)).toHaveTextContent('1');
});

it('says who uploaded it, and which rows were refused and why; the corrected file is uploaded from there', async () => {
  const api = setup();
  await api.save(api.mixed);
  const { user } = await api.start();
  const drawer = await details(user);
  expect(drawer.getByText('سارة الاختبارية')).toBeVisible();
  const rows = await drawer.findAllByRole('listitem');
  expect(rows).toHaveLength(2);
  expect(rows[0]).toHaveTextContent(`صف 3 ${api.paid[1]!.full_name_ar}`);
  expect(rows[0]).toHaveTextContent('اكتب المبلغ.');
  expect(rows[1]).toHaveTextContent('صف 4 الرقم الوظيفي فارغ أو ليس رقمًا وظيفيًا');
  await user.click(drawer.getByRole('button', { name: 'ارفع الملف بعد تصحيحه' }));
  expect(await screen.findByRole('dialog', { name: /^رفع ملف الإضافات والخصومات/ })).toBeVisible();
  await closePanel(user);
  await waitFor(() => expect(screen.getByRole('button', { name: 'عرض التفاصيل' })).toHaveFocus());
});

it('asks for the refused rows only with the right to enter amounts, and says why they are missing', async () => {
  let asked = 0;
  const extra = [http.get('*/v1/payroll/runs/:runId/entries-excel/refused', () => { asked += 1; return undefined; })];
  const api = setup({ extra, rights: READER });
  await api.save(api.mixed);
  const { user } = await api.start();
  const drawer = await details(user);
  expect(drawer.getByText('الصفوف المرفوضة يراها من يستطيع إدخال المبالغ في هذا المسير.')).toBeVisible();
  expect(drawer.queryByRole('button', { name: /^ارفع/ })).toBeNull();
  expect(asked).toBe(0);
});

it('does not show the rows of another file under the numbers of this one', async () => {
  const api = setup();
  await api.save(api.mixed);
  const { user } = await api.start();
  await screen.findByRole('region', STRIP);
  // Somebody else corrects the file meanwhile.
  api.run.last_entry_file = { ...api.run.last_entry_file!, at: '2030-01-01T00:00:00Z', refused: 1 };
  const drawer = await details(user);
  expect(await drawer.findByText(/تغيّر آخر ملف مرفوع/)).toBeVisible();
  expect(drawer.queryByRole('listitem')).toBeNull();
});

it('stands before the first calculation too, and without refused rows asks for nothing', async () => {
  let asked = 0;
  const api = setup({ calculated: false, locale: 'en', extra: [http.get('*/v1/payroll/runs/:runId/entries-excel/refused', () => { asked += 1; return undefined; })] });
  await api.save(api.text(`${api.paid[0]!.employee_code},,إضافة,مكافأة نجاح,500,,`));
  const { user } = await api.start();
  const strip = within(await screen.findByRole('region', { name: 'Last uploaded file' }));
  await user.click(strip.getByRole('button', { name: 'View details' }));
  const drawer = within(await screen.findByRole('dialog', { name: 'Last uploaded file' }));
  expect(drawer.getByText('Sara Test')).toBeVisible();
  expect(drawer.getByRole('button', { name: 'Upload another file' })).toBeVisible();
  expect(asked).toBe(0);
});

it('says that the rows are not shown now, 30 days after the file', async () => {
  const api = setup({ extra: [http.get('*/v1/payroll/runs/:runId/entries-excel/refused', () => HttpResponse.json({ at: api.run.last_entry_file!.at, items: [] }))] });
  await api.save(api.mixed);
  const { user } = await api.start();
  const drawer = await details(user);
  expect(await drawer.findByText(/غير معروضة الآن: تظهر 30 يومًا/)).toBeVisible();
  expect(drawer.queryByRole('listitem')).toBeNull();
});
