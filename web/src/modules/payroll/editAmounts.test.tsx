import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { reachMode } from '@/modules/roles/rolesModel';
import { renderScreen } from '@/test/fakeApi';
import { mayCorrect } from './correctionModel';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { CourtDecisionsSection } from './sending/CourtDecisions';
import { openEntries, openNotes, closePanel, exportChoices } from './run/runPageTestKit';

// The amounts of a run have their own right (T-0244 S3): who prepares the run is not always who may change money.
vi.setConfig({ testTimeout: 30_000 });
configure({ asyncUtilTimeout: 8_000 });

const BASE = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const BOTH = grantedPermissions([...BASE, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const MANAGE_ONLY = grantedPermissions([...BASE, PERMISSION.payrollRunManage]);
const AMOUNTS_ONLY = grantedPermissions([...BASE, PERMISSION.payrollRunEditAmounts]);

const NO_RIGHT = /so here you can't add, change or delete additions and deductions/;
const DENIED = "Not saved: you don't have the right to change the amounts in the run table. Ask the account owner.";
const forbidden = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const person = people.employees[0]!;
  // Not the first one: he is the signed-in user.
  const other = people.employees.find((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE' && one.id !== person.id)!;
  return {
    db,
    run,
    client,
    name: person.full_name_en,
    nameAr: person.full_name_ar,
    other,
    add: () => payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 500_000 }),
    calculate: () => payrollApi.calculate(client, run.id),
    show: (permissions = BOTH, locale: 'ar' | 'en' = 'en') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }),
  };
}

/** Every `source` the screen sent with an entry write, in order; the request then goes on to the mock server. */
function sources() {
  const seen: Array<string | null> = [];
  const note = ({ request }: { request: Request }) => {
    seen.push(new URL(request.url).searchParams.get('source'));
    return undefined;
  };
  return {
    seen,
    handlers: [
      http.post('*/v1/payroll/runs/:runId/entries', note),
      http.patch('*/v1/payroll/runs/:runId/entries/:entryId', note),
      http.delete('*/v1/payroll/runs/:runId/entries/:entryId', note),
    ],
  };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('where an entry was written goes to its audit row', () => {
  it('the table cell sends TABLE_CELL for adding and deleting', async () => {
    const watch = sources();
    const api = setup(watch.handlers);
    await api.calculate();
    const { user } = api.show(BOTH, 'ar');
    await user.click(await screen.findByRole('button', { name: `أضف: حسم (${api.nameAr})` }));
    const dialog = within(await screen.findByRole('dialog', { name: `حسم من راتب ${api.nameAr}` }));
    await user.type(dialog.getByRole('combobox', { name: /^النوع/ }), 'كسر جهاز');
    await user.type(dialog.getByLabelText(/المبلغ بالريال/), '75');
    await user.click(dialog.getByRole('button', { name: 'احفظ الحسم' }));
    await waitFor(() => expect(api.db.entries).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await user.click(await screen.findByRole('button', { name: /لم يُحسب بعد عدّل أو احذف/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حذف/ }));
    await user.click(within(await screen.findByRole('dialog', { name: /^حذف/ })).getByRole('button', { name: 'حذف' }));
    await waitFor(() => expect(api.db.entries).toEqual([]));
    expect(watch.seen).toEqual(['TABLE_CELL', 'TABLE_CELL']);
  });

  it('the list of entries sends ENTRY_LIST', async () => {
    const watch = sources();
    const api = setup(watch.handlers);
    await api.add();
    watch.seen.length = 0;
    const { user } = api.show();
    await openEntries(user);
    const list = await screen.findByRole('region', { name: 'Additions, deductions and overtime' });
    await user.click(within(list).getByRole('button', { name: /^Delete/ }));
    await user.click(within(await screen.findByRole('dialog', { name: /^Delete/ })).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(api.db.entries).toEqual([]));
    expect(watch.seen).toEqual(['ENTRY_LIST']);
  });
});

describe('without the right to change the amounts', () => {
  it('he still calculates the run; adding, the Excel file and the cell edits are gone, and the notes say why', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    const { user } = api.show(MANAGE_ONLY);
    const notes = await openNotes(user);
    expect(notes.getByText(NO_RIGHT)).toBeVisible();
    expect(notes.queryByText('Nothing can be changed in this run now.')).toBeNull();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: /^Add:/ })).toBeNull();
    expect(await exportChoices(user)).not.toContain('Upload additions and deductions');
    await user.click(await screen.findByRole('button', { name: /entered this month/ }));
    const cell = within(await screen.findByRole('dialog'));
    expect(cell.queryByRole('button', { name: /^Delete/ })).toBeNull();
    expect(cell.queryByRole('button', { name: /^Edit/ })).toBeNull();
    await user.click(cell.getByRole('button', { name: 'Close' }));
    // Sending stays with the managing right.
    expect(screen.getByRole('button', { name: 'Send run for approval' })).toBeEnabled();
  });

  it('with the amounts right alone he enters amounts but does not calculate', async () => {
    const api = setup();
    await api.calculate();
    const { user } = api.show(AMOUNTS_ONLY);
    expect(await screen.findByRole('button', { name: `Add: Deduction (${api.name})` })).toBeVisible();
    expect(await exportChoices(user)).toContain('Upload additions and deductions');
    expect((await openNotes(user)).queryByText(NO_RIGHT)).toBeNull();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: 'Send run for approval' })).toBeNull();
  });

  it('the bar of what is not calculated yet says who calculates it (u816-5)', async () => {
    const api = setup();
    await api.calculate();
    await api.add();
    api.show(AMOUNTS_ONLY);
    const bar = await screen.findByRole('region', { name: /not calculated yet/i });
    expect(bar).toHaveTextContent('Somebody who may manage payroll runs recalculates it before it goes for approval.');
    expect(within(bar).queryByRole('button')).toBeNull();
  });

  it('a 403 from the server names the missing right', async () => {
    const api = setup([http.delete('*/v1/payroll/runs/:runId/entries/:entryId', forbidden)]);
    await api.add();
    await api.calculate();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: /entered this month/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^Delete/ }));
    const confirm = within(await screen.findByRole('dialog', { name: /^Delete/ }));
    await user.click(confirm.getByRole('button', { name: 'Delete' }));
    expect(await confirm.findByRole('alert')).toHaveTextContent(DENIED);
    expect(api.db.entries).toHaveLength(1);
  });
});

describe('money moved by managing: both rights', () => {
  it('a court decision is recorded only with both; one of them alone gets the reason', async () => {
    const api = setup();
    for (const [permissions, may] of [[BOTH, true], [MANAGE_ONLY, false], [AMOUNTS_ONLY, false]] as const) {
      const { unmount } = renderScreen(<CourtDecisionsSection employeeId={api.other.id} name="X" />, { client: api.client, permissions, locale: 'en' });
      expect(await screen.findByText('No decision is recorded.')).toBeVisible();
      expect(!!screen.queryByRole('button', { name: 'Record a court decision' })).toBe(may);
      expect(!!screen.queryByText('This needs two rights: managing payroll runs, and changing the amounts in the run table.')).toBe(!may);
      unmount();
    }
  });

  it('a 403 on recording one says both rights are needed', async () => {
    const api = setup([http.post('*/v1/payroll/employees/:employeeId/court-decisions', forbidden)]);
    const { user } = renderScreen(<CourtDecisionsSection employeeId={api.other.id} name="X" />, { client: api.client, permissions: BOTH, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record a court decision' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Number of the decision/), '7');
    await user.type(dialog.getByLabelText(/^Date of the decision/), todayCivilDate());
    await user.type(dialog.getByLabelText(/^Amount a month/), '3000');
    await user.click(dialog.getByRole('button', { name: 'Record the decision' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/^Not saved: this needs the rights to manage payroll runs and to change the amounts/);
  });

  it('payslip corrections ask for both', () => {
    expect(mayCorrect(BOTH)).toBe(true);
    expect(mayCorrect(MANAGE_ONLY)).toBe(false);
    expect(mayCorrect(AMOUNTS_ONLY)).toBe(false);
  });
});

it('the roles screen says its reach is company-wide for now, as for managing runs', () => {
  expect(reachMode({ code: 'payroll.run.edit_amounts', scoped: false })).toBe('notYet');
});
