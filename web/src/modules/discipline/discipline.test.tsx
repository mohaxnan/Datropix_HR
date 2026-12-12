import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type DisciplineDb, createDisciplineDb, createDisciplineHandlers } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { DISCIPLINE_PATHS } from './paths';
import { EmployeeDisciplineTab, ViolationPage, ViolationsPage } from './ViolationsPages';
import { ViolationTypesPage } from './ViolationTypesPage';

vi.setConfig({ testTimeout: 25_000 });

const HR_ADMIN = grantedPermissions([PERMISSION.disciplineRead, PERMISSION.disciplineRecord, PERMISSION.disciplineRuleManage]);
const READER = grantedPermissions([PERMISSION.disciplineRead]);

/** `YYYY-MM-DD` ± days. */
function shift(civil: string, days: number): string {
  return new Date(Date.parse(`${civil}T00:00:00Z`) + days * 86_400_000).toISOString().slice(0, 10);
}

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db: DisciplineDb = createDisciplineDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createDisciplineHandlers(db)]);
  return { client, db, people };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Violations table', () => {
  it('shows each violation with the penalty of every repetition', async () => {
    const { client } = mockApi();
    renderScreen(<ViolationTypesPage />, { client, permissions: READER });
    const table = await screen.findByRole('table', { name: 'لائحة المخالفات والجزاءات' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 4);
    const late = within(table).getByRole('rowheader', { name: /التأخر عن العمل حتى 15 دقيقة/ }).closest('tr')!;
    expect(within(late).getByText('إنذار كتابي')).toBeInTheDocument();
    expect(within(late).getByText('خصم 5٪ من أجر يوم')).toBeInTheDocument();
    const absence = within(table).getByRole('rowheader', { name: /الغياب يومًا/ }).closest('tr')!;
    expect(within(absence).getByText('خصم أجر 2 يوم')).toBeInTheDocument();
    expect(within(absence).getByText('إيقاف عن العمل 4 يوم بدون أجر')).toBeInTheDocument();
    expect(screen.getByText(/لم يراجعها أحد بعد/)).toBeInTheDocument();
    expect(within(table).getByText('تحتاج مراجعة')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إضافة مخالفة' })).toBeNull();
  });

  it('lets an HR admin edit the steps of a violation', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<ViolationTypesPage />, { client, permissions: HR_ADMIN, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Violations and penalties table' });
    const smoking = within(table).getByRole('rowheader', { name: /Smoking/ }).closest('tr')!;
    await user.click(within(smoking).getByRole('button', { name: /Edit/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit violation' });
    expect(within(dialog).getByLabelText(/^Code/)).toBeDisabled();
    const second = within(dialog).getByLabelText(/time 2\)/);
    await user.clear(second);
    await user.type(second, '600');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText(/between 0.01 and 500/)).toBeInTheDocument();
    await user.clear(second);
    await user.type(second, '50');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types[2]!.penalties[1]).toEqual({ kind: 'DEDUCTION', deduction_bp: 5_000, suspension_days: null }));
    expect(db.types[2]!.needs_verification).toBe(false);
    expect(await screen.findByText('“Smoking in a banned area” was saved.')).toBeInTheDocument();
  });

  it('adds a violation type', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<ViolationTypesPage />, { client, permissions: HR_ADMIN, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add a violation' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a violation to the table' });
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'استخدام الجوال أثناء العمل');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Phone use at work');
    await user.type(within(dialog).getByLabelText(/^Code/), 'phone_use');
    await user.type(within(dialog).getByLabelText(/^Section/), 'work_organisation');
    await user.type(within(dialog).getByLabelText(/time 2\)/), '10');
    await user.type(within(dialog).getByLabelText(/time 3\)/), '25');
    await user.type(within(dialog).getByLabelText(/Suspension days \(time 4\)/), '1');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.types).toHaveLength(5));
    expect(db.types[4]).toMatchObject({ code: 'phone_use', category: 'WORK_ORGANISATION', active: true });
    expect(db.types[4]!.penalties.map((p) => p.kind)).toEqual(['WRITTEN_WARNING', 'DEDUCTION', 'DEDUCTION', 'SUSPENSION']);
  });
});

describe('Record a violation', () => {
  it('shows the proposed penalty with the repeat count, then records and sends it for approval', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: HR_ADMIN });
    await user.click(await screen.findByRole('button', { name: 'تسجيل مخالفة' }));
    const dialog = await screen.findByRole('dialog', { name: 'تسجيل مخالفة' });
    expect(within(dialog).getByText(/اختر الموظف والمخالفة وتاريخها/)).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(within(dialog).getByLabelText(/^الموظف/), people.employees[0]!.id);
    await user.selectOptions(within(dialog).getByLabelText(/^المخالفة/), 'late_up_to_15_min');
    // Two earlier lates, but only the approved (notified) one counts (Labour Law Art. 68, T-0128)
    // → the 2nd step: 5% of a 300 SAR day = 15 SAR.
    expect(await within(dialog).findByText(/خصم 5٪ من أجر يوم/)).toBeInTheDocument();
    expect(within(dialog).getByText(/المرة الثانية/)).toBeInTheDocument();
    expect(within(dialog).getByText(/سبقتها مخالفات مماثلة خلال 180 يومًا: 1/)).toBeInTheDocument();
    expect(within(dialog).getByText('15.00')).toBeInTheDocument();
    expect(within(dialog).getByText('300.00')).toBeInTheDocument();

    await user.click(within(dialog).getByRole('button', { name: 'سجّل وأرسل للاعتماد' }));
    expect(within(dialog).getByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^محضر التحقيق/), 'تأخر 14 دقيقة.');
    await user.click(within(dialog).getByRole('button', { name: 'سجّل وأرسل للاعتماد' }));
    await waitFor(() => expect(db.violations).toHaveLength(4));
    const created = db.violations[3]!;
    expect(created).toMatchObject({ occurrence: 2, prior_count: 1, deduction_amount: 1_500, status: 'PENDING_APPROVAL' });
    expect(window.location.pathname).toBe(DISCIPLINE_PATHS.violation(created.id));
    expect(window.location.search).toBe('?new=1');
  });

  it('refuses a discovery date more than 30 days ago on the field, before anything is sent (Art. 69)', async () => {
    const posted = vi.fn();
    const { client, db, people } = mockApi([
      http.post('*/v1/discipline/violations', () => {
        posted();
        return undefined;
      }),
    ]);
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: HR_ADMIN });
    await user.click(await screen.findByRole('button', { name: 'تسجيل مخالفة' }));
    const dialog = await screen.findByRole('dialog', { name: 'تسجيل مخالفة' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(5));
    const occurred = within(dialog).getByLabelText(/^تاريخ المخالفة/) as HTMLInputElement;
    const today = occurred.value;
    await user.selectOptions(within(dialog).getByLabelText(/^الموظف/), people.employees[0]!.id);
    await user.selectOptions(within(dialog).getByLabelText(/^المخالفة/), 'late_up_to_15_min');
    await user.clear(occurred);
    await user.type(occurred, shift(today, -40));
    const discovered = within(dialog).getByLabelText(/^تاريخ اكتشافها/) as HTMLInputElement;
    expect(discovered.min).toBe(shift(today, -30));
    await user.type(discovered, shift(today, -31));
    // Shown on the field while typing, not only after saving.
    expect(await within(dialog).findByText(/مضى أكثر من 30 يومًا على اكتشاف المخالفة/)).toBeInTheDocument();
    expect(discovered).toHaveAttribute('aria-invalid', 'true');
    await user.type(within(dialog).getByLabelText(/^محضر التحقيق/), 'تأخر 14 دقيقة.');
    await user.click(within(dialog).getByRole('button', { name: 'سجّل وأرسل للاعتماد' }));
    expect(within(dialog).getByText(/المادة 69 من نظام العمل/)).toBeInTheDocument();
    expect(posted).not.toHaveBeenCalled();
    expect(db.violations).toHaveLength(3);
    // Fixed: the message goes away.
    await user.clear(discovered);
    await user.type(discovered, shift(today, -30));
    await waitFor(() => expect(within(dialog).queryByText(/مضى أكثر من 30 يومًا على اكتشاف المخالفة/)).toBeNull());
  });

  it('shows its own message when the server refuses the discovery date (422 DISCOVERED_OVER_30_DAYS_AGO)', async () => {
    const { client, people } = mockApi([
      http.post('*/v1/discipline/violations', () =>
        HttpResponse.json(
          {
            error: {
              code: 'VALIDATION_FAILED',
              message: 'invalid',
              request_id: null,
              details: [{ field: 'discovered_on', code: 'DISCOVERED_OVER_30_DAYS_AGO' }],
            },
          },
          { status: 422 },
        ),
      ),
    ]);
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: HR_ADMIN, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record a violation' }));
    const dialog = await screen.findByRole('dialog', { name: 'Record a violation' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(within(dialog).getByLabelText(/^Employee/), people.employees[0]!.id);
    await user.selectOptions(within(dialog).getByRole('combobox', { name: /^Violation/ }), 'late_up_to_15_min');
    await user.type(within(dialog).getByLabelText(/^Investigation record/), 'Late 14 minutes.');
    await user.click(within(dialog).getByRole('button', { name: /Record and send/ }));
    expect(await within(dialog).findByText(/More than 30 days have passed since the violation was discovered, so no penalty/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Discovered on/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('warns that a dismissal needs the end-of-service step', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<EmployeeDisciplineTab employeeId={people.employees[2]!.id} />, { client, permissions: HR_ADMIN, locale: 'en' });
    expect(await screen.findByText('No violations')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Record a violation' }));
    const dialog = await screen.findByRole('dialog', { name: 'Record a violation' });
    expect(within(dialog).queryByLabelText(/^Employee/)).toBeNull();
    await waitFor(() => expect(within(dialog).getByRole('option', { name: 'Assault on co-workers' })).toBeInTheDocument());
    await user.selectOptions(within(dialog).getByRole('combobox', { name: /^Violation/ }), 'assault_at_work');
    expect(await within(dialog).findByText(/Dismissal without the end-of-service award/)).toBeInTheDocument();
    expect(within(dialog).getByText(/ending the contract and the end-of-service settlement are a separate step/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/Deduction amount/)).toBeNull();
  });
});

describe('Violations list and detail', () => {
  it('lists every violation and filters by status and employee', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: HR_ADMIN });
    const table = await screen.findByRole('table', { name: 'المخالفات المسجلة' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 3);

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'المخالفات المسجلة' })).getAllByRole('row')).toHaveLength(1 + 1));
    await user.click(screen.getByRole('button', { name: 'الكل' }));
    await waitFor(() => expect(screen.getByRole('option', { name: new RegExp(people.employees[1]!.full_name_ar) })).toBeInTheDocument());
    await user.selectOptions(screen.getByLabelText('الموظف'), people.employees[1]!.id);
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'المخالفات المسجلة' })).getAllByRole('row')).toHaveLength(1 + 1));
    expect(within(screen.getByRole('table', { name: 'المخالفات المسجلة' })).getByText('خصم أجر 2 يوم')).toBeInTheDocument();
  });

  it('shows a pending violation with its approval link and frozen penalty', async () => {
    const { client, db } = mockApi();
    const pending = db.violations[1]!;
    renderScreen(<ViolationPage id={pending.id} />, { client, permissions: READER, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Late up to 15 minutes' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${pending.approval_request_id}`);
    expect(screen.getByText('Deduction of 5% of a day\'s wage')).toBeInTheDocument();
    expect(screen.getByText('2nd time — similar violations within 180 days: 1')).toBeInTheDocument();
    expect(screen.getByText(/said that the reason|زحمة الطريق/)).toBeInTheDocument();
  });

  it('says the investigation record is hidden when the violation concerns the user (T-0136)', async () => {
    const { client, db } = mockApi();
    const own = db.violations[1]!;
    own.investigation_notes = null;
    renderScreen(<ViolationPage id={own.id} />, { client, permissions: HR_ADMIN, locale: 'en' });
    expect(await screen.findByText('The investigation record is hidden from you because this violation concerns you.')).toBeInTheDocument();
    expect(screen.queryByText(/زحمة الطريق/)).toBeNull();
  });

  it('shows not found and the denied state', async () => {
    const { client } = mockApi();
    const { unmount } = renderScreen(<ViolationPage id="d1000000-0000-4000-8000-0000000000ff" />, { client });
    expect(await screen.findByText('المخالفة غير موجودة')).toBeInTheDocument();
    unmount();
    const denied = mockApi([
      http.get('*/v1/discipline/violations', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<ViolationsPage />, { client: denied.client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});
