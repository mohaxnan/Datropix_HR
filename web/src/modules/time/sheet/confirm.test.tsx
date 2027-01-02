import { addDays, todayCivilDate } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { storeOvertimeRequest } from '@/mocks/overtimeRequestHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { saveBlob } from '@/modules/letters/lettersModel';
import { renderScreen } from '@/test/fakeApi';
import { TIME_PATHS } from '../paths';
import { AttendanceCalendarPage } from '../AttendanceCalendarPage';
import { waitingDifferencesOf } from './confirmModel';
import { sheetApi } from './sheetApi';
import { DAYS, ENTITY, MANAGER, MONTH, type Setup, open, setUp } from './sheetTestKit';
import type { SheetDifference } from './sheetTypes';
import { WaitingDifferences } from './WaitingDifferences';

vi.mock('@/modules/letters/lettersModel', async (original) => ({ ...(await original<object>()), saveBlob: vi.fn() }));

const KEY = { entity: ENTITY, month: MONTH, group: null };
const THIS_MONTH = monthOf(todayCivilDate());
const inWords = (month: string) =>
  new Intl.DateTimeFormat('en', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));
/** HR who prepares the sheet and may not confirm it. */
const PREPARES = grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.timeSheetManage]);

const at = (month: string) => window.history.replaceState(null, '', `/time/sheet?entity=${ENTITY}&month=${month}`);
const posts = (setup: Setup, end: string) => setup.seen.filter((call) => call.method === 'POST' && call.path.endsWith(end));

type User = Awaited<ReturnType<typeof open>>['user'];
async function ask(user: User) {
  await user.click(screen.getByRole('button', { name: 'Confirm the sheet' }));
  return screen.findByRole('dialog');
}
const send = (user: User, dialog: HTMLElement) => user.click(within(dialog).getByRole('button', { name: 'Confirm the sheet' }));

/** Confirms the sheet through the API, as a colleague would. */
async function confirmNow(setup: Setup) {
  const sheet = await sheetApi.get(setup.client, KEY);
  const done = await sheetApi.confirm(setup.client, KEY, { facts_key: sheet.data!.facts_key! });
  if (!done.data) throw new Error('not confirmed');
}
async function firstDifference(setup: Setup): Promise<SheetDifference> {
  const list = await sheetApi.differences(setup.client, ENTITY, { month: MONTH });
  return list.data!.items[0]!;
}

beforeEach(() => {
  window.localStorage.clear();
  at(MONTH);
});
afterEach(() => {
  vi.mocked(saveBlob).mockClear();
});

describe('confirming the month', () => {
  it('shows the summary first, confirms only after it, and turns the sheet read only', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.drop(2, DAYS[3]!, 'OUT');
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Confirm absence: / }));
    await screen.findByText(/^Saved: /);

    const dialog = await ask(user);
    expect(await within(dialog).findByRole('heading', { name: `Confirm the ${inWords(MONTH)} attendance sheet` })).toHaveFocus();
    const line = (label: string) => within(dialog).getByText(label).closest('div')!;
    expect(line('Legal entity')).toHaveTextContent('Example Trading Co.');
    expect(line('Month')).toHaveTextContent(inWords(MONTH));
    expect(line('Employees on the sheet')).toHaveTextContent('4 employees');
    expect(line('Absence without leave')).toHaveTextContent('1 day (1 employee)');
    expect(line('Days with a missing punch')).toHaveTextContent('1 day');
    expect(within(dialog).getByText('1 row is still undecided. Its day is confirmed as computed.')).toBeInTheDocument();
    expect(within(dialog).getByText('The pay run takes its attendance numbers from this sheet once it is confirmed.')).toBeInTheDocument();
    expect(posts(setup, '/confirm')).toHaveLength(0);

    await send(user, dialog);
    expect(await screen.findByText(`The ${inWords(MONTH)} sheet is confirmed. Calculate the pay run of the month now, or recalculate it if it was calculated before.`)).toBeInTheDocument();
    expect(await screen.findByText(new RegExp(`^Confirmed by ${setup.name(0)} on .* · version 1$`))).toBeInTheDocument();
    expect(screen.getByText(/stored and read only/)).toBeInTheDocument();
    await waitFor(() => expect(document.getElementById('sheet-state')).toHaveFocus());
    expect(screen.queryByRole('button', { name: 'Confirm the sheet' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Left undecided at confirmation (1)' }));
    expect(await screen.findByText(/^Missing punch · In/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^(Add the missing time|Other options): / })).not.toBeInTheDocument();
    expect(window.location.search).toBe(`?entity=${ENTITY}&month=${MONTH}`);
  });

  it('names what must be decided and leads to it, without asking the server', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    expect(screen.getByText('Something still stops the confirmation.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Needs your decision (1)' }));
    const dialog = await ask(user);
    expect(await within(dialog).findByText('1 row of absence or overtime is not decided yet. The sheet cannot be confirmed before that.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Show the rows' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    const section = screen.getByRole('button', { name: 'Needs your decision (1)' });
    expect(section).toHaveAttribute('aria-expanded', 'true');
    await waitFor(() => expect(section).toHaveFocus());
    expect(posts(setup, '/confirm')).toHaveLength(0);
  });

  it('stops at any open row when the company chose so', async () => {
    const setup = setUp();
    setup.sheet.policy.open_exceptions = 'STOP';
    setup.drop(1, DAYS[2]!, 'OUT');
    const { user } = await open(setup);
    expect(await within(await ask(user)).findByText(/^1 row is not decided\. The company chose to stop/)).toBeInTheDocument();
  });

  it('says from when a running month can be confirmed', async () => {
    at(THIS_MONTH);
    const { user } = await open(setUp());
    expect(screen.getByText(/^You can confirm from /)).toBeInTheDocument();
    expect(await within(await ask(user)).findByText(/^The days of this sheet are not over yet\. You can confirm from /)).toBeInTheDocument();
  });

  it('says who can confirm when the caller does not reach everybody', async () => {
    const setup = setUp();
    setup.sheet.narrowReach = true;
    const { user } = await open(setup);
    expect(await within(await ask(user)).findByText(/your access must cover every employee on the sheet/)).toBeInTheDocument();
  });

  it('shows was and now when the facts changed meanwhile, and confirms only the new numbers', async () => {
    const setup = setUp();
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    setup.drop(3, DAYS[2]!); // another entity: no effect here
    setup.drop(1, DAYS[4]!, 'IN');
    setup.punch(1, DAYS[4]!, '08:40', 'IN');
    await send(user, dialog);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('The numbers changed after you read them, so the sheet was not confirmed.');
    const late = within(dialog).getByText('Late').closest('div')!;
    expect(late).toHaveTextContent('40 minutes');
    expect(late).toHaveTextContent('Was: 0 minutes');
    await send(user, dialog);
    expect(await screen.findByText(/sheet is confirmed\. Calculate the pay run of the month now/)).toBeInTheDocument();
    expect(posts(setup, '/confirm')).toHaveLength(2);
  });

  it('says so when the facts changed and the totals did not', async () => {
    const setup = setUp();
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    const real = setup.sheet.exclusions;
    // The key covers more than the totals.
    real.set('x', { reason: 'other', excluded_by: null, excluded_at: '2026-12-01T00:00:00Z' });
    await send(user, dialog);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('The totals below are the same.');
  });

  it('names the colleague who confirmed first', async () => {
    const setup = setUp();
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    await confirmNow(setup);
    await send(user, dialog);
    expect(await within(dialog).findByRole('heading', { name: `The ${inWords(MONTH)} sheet is already confirmed` })).toBeInTheDocument();
    expect(within(dialog).getByText(new RegExp(`^Confirmed by ${setup.name(0)} on .*Nothing new was saved\\.$`))).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Back to the sheet' }));
    expect(await screen.findByText(/· version 1$/)).toBeInTheDocument();
  });

  it('waits for a pay run that is being processed', async () => {
    const setup = setUp();
    setup.sheet.payrollBusy = true;
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    await send(user, dialog);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('The pay run of this month is being processed.');
  });

  it.each([
    ['differences', /^1 difference from an earlier month/],
    ['items', /^1 row of absence or overtime is not decided yet/],
  ])('lists what became open after the summary was read: %s', async (field, words) => {
    let refuse = true;
    const setup = setUp({
      extra: [
        http.post('*/v1/time/sheets/:entity/:month/confirm', () => {
          if (!refuse) return undefined;
          refuse = false;
          return HttpResponse.json({ error: { code: 'CONFLICT', message: '', request_id: null, details: [{ field, code: 'ITEMS_OPEN' }] } }, { status: 409 });
        }),
        http.get('*/v1/time/sheets/:entity/:month', async () => {
          if (refuse || field === 'items') return undefined;
          const sheet = await sheetApi.get(setUp().client, KEY);
          return HttpResponse.json({ ...sheet.data!, differences: { earlier: 1, since_confirmed: 0, added: 0 } });
        }),
      ],
    });
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    if (field === 'items') setup.drop(1, DAYS[2]!);
    await send(user, dialog);
    expect(await within(dialog).findByText(words)).toBeInTheDocument();
  });

  it.each([
    ['differences', /^The sheet was not confirmed, because a difference from an earlier month still waited/],
    ['items', /^The sheet was not confirmed, because a row still waited/],
  ])('gives the reason of the server when the sheet read afterwards shows none open: %s', async (field, words) => {
    let refuse = true;
    const setup = setUp({
      extra: [
        http.post('*/v1/time/sheets/:entity/:month/confirm', () => {
          if (!refuse) return undefined;
          refuse = false;
          return HttpResponse.json({ error: { code: 'CONFLICT', message: '', request_id: null, details: [{ field, code: 'ITEMS_OPEN' }] } }, { status: 409 });
        }),
      ],
    });
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    await send(user, dialog);
    expect(await within(dialog).findByText(words)).toBeInTheDocument();
    expect(within(dialog).queryByText(/changed after you read/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Read the sheet again' }));
    await within(dialog).findByText('0 days');
    await send(user, dialog);
    expect(await screen.findByText(/· version 1$/)).toBeInTheDocument();
  });

  it('a failure that is not a refusal keeps the summary and can be sent again', async () => {
    let calls = 0;
    const setup = setUp({
      extra: [
        http.post('*/v1/time/sheets/:entity/:month/confirm', () => {
          calls += 1;
          return calls === 1 ? HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 }) : undefined;
        }),
      ],
    });
    const { user } = await open(setup);
    const dialog = await ask(user);
    await within(dialog).findByText('0 days');
    await send(user, dialog);
    expect(await within(dialog).findByRole('alert')).toBeInTheDocument();
    await send(user, dialog);
    expect(await screen.findByText(/· version 1$/)).toBeInTheDocument();
  });

  it('confirms a month without punches with no effect, and only with a reason', async () => {
    const setup = setUp({ punches: false });
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Confirm the sheet without punches' }));
    const dialog = await screen.findByRole('dialog');
    const submit = await within(dialog).findByRole('button', { name: 'Confirm the sheet without punches' });
    await user.click(submit);
    expect(within(dialog).getByText('Write the reason.')).toBeInTheDocument();
    expect(posts(setup, '/confirm')).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/Why it is confirmed without punches/), 'No device yet');
    // A punch arrives before it is sent.
    setup.punch(1, DAYS[2]!, '08:00', 'IN');
    await user.click(submit);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Punches have arrived for this month');
    setup.drop(1, DAYS[2]!);
    await user.click(within(dialog).getByRole('button', { name: 'Back to the sheet' }));
    const again = await ask(user);
    await user.type(await within(again).findByLabelText(/Why it is confirmed without punches/), 'No device yet');
    await user.click(within(again).getByRole('button', { name: 'Confirm the sheet without punches' }));
    expect(await screen.findByText('Confirmed without punches: it has no absence, late arrival or overtime for anyone.')).toBeInTheDocument();
    expect(posts(setup, '/confirm').at(-1)!.body).toMatchObject({ without_effect: true, reason: 'No device yet' });
  });

  it('is offered only to someone who may confirm; the others read who does it', async () => {
    const setup = setUp();
    await open(setup, { permissions: PREPARES });
    expect(await screen.findByText('Someone with access to confirm the sheet does that.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Confirm the sheet' })).not.toBeInTheDocument();
  });
});

describe('a confirmed sheet', () => {
  it('turns read only for someone who still had it open', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!, 'OUT');
    const { user } = await open(setup);
    const other = await screen.findByRole('button', { name: /^Other options: / });
    await confirmNow(setup);
    await user.click(other);
    await user.click(await screen.findByRole('menuitem', { name: 'Keep the day as it is' }));
    expect(await screen.findByText(/stored and read only/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Other options: / })).not.toBeInTheDocument();
    expect(setup.sheet.decisions).toHaveLength(0);
  });

  it('is opened again with a reason, and the history keeps each step', async () => {
    const setup = setUp();
    await confirmNow(setup);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Reopen the sheet' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Why you reopen it/), 'Short');
    await user.click(within(dialog).getByRole('button', { name: 'Reopen the sheet' }));
    expect(within(dialog).getByText('Write 10 to 300 characters.')).toBeInTheDocument();
    expect(posts(setup, '/reopen')).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/Why you reopen it/), ' of one employee');
    await user.click(within(dialog).getByRole('button', { name: 'Reopen the sheet' }));
    expect(await screen.findByText('Open · reopened')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Sheet history' }));
    const items = within(await screen.findByRole('list', { name: 'Sheet history' })).getAllByRole('listitem');
    expect(items[0]).toHaveTextContent(/^Reopened · after version 1.*Reason: Short of one employee$/);
    expect(items[1]).toHaveTextContent(new RegExp(`^Confirmed · version 1${setup.name(0)}`));
  });

  it.each([
    ['SENT', /with the approver/],
    ['APPROVED', /is approved/],
    ['LOCKED', /is locked/],
  ] as const)('says why it cannot be opened again: pay run %s', async (state, words) => {
    const setup = setUp();
    await confirmNow(setup);
    setup.sheet.payRuns.set(`${ENTITY}|${MONTH}`, state);
    await open(setup);
    expect(screen.getByText('Confirmed · pay run sent')).toBeInTheDocument();
    expect(screen.getByText(words)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reopen the sheet' })).not.toBeInTheDocument();
  });

  it.each([
    ['PAYROLL_SENT', (setup: Setup): void => void setup.sheet.payRuns.set(`${ENTITY}|${MONTH}`, 'SENT'), /was sent for approval/],
    ['PAYROLL_BUSY', (setup: Setup): void => void (setup.sheet.payrollBusy = true), /is being processed/],
    ['OUT_OF_REACH', (setup: Setup): void => void (setup.sheet.narrowReach = true), /must cover every employee/],
    ['NOT_CONFIRMED', (setup: Setup): void => void (setup.sheet.records.get(`${ENTITY}|${MONTH}`)!.confirmed = null), /already open/],
  ] as const)('shows a refused reopening with what to do: %s', async (_, change, words) => {
    const setup = setUp();
    await confirmNow(setup);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Reopen the sheet' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Why you reopen it/), 'A late correction');
    change(setup);
    await user.click(within(dialog).getByRole('button', { name: 'Reopen the sheet' }));
    expect(await within(dialog).findByText(words)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Why you reopen it/)).toHaveValue('A late correction');
  });

  it('downloads both files, and says what to do when one is too long', async () => {
    const setup = setUp();
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Download PDF' }));
    await waitFor(() => expect(saveBlob).toHaveBeenCalledWith(`attendance-sheet-${MONTH}-draft.pdf`, expect.anything()));
    await act(() => confirmNow(setup));
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    await screen.findByText(/· version 1$/);
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    await waitFor(() => expect(saveBlob).toHaveBeenCalledWith(`attendance-sheet-${MONTH}.xlsx`, expect.anything()));
    setup.sheet.tooManyRows = true;
    await user.click(screen.getByRole('button', { name: 'Download PDF' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Choose one department, then download its file.');
  });

  it('offers a manager neither files, nor history, nor answers', async () => {
    const setup = setUp();
    await confirmNow(setup);
    await open(setup, { permissions: MANAGER });
    expect(screen.getByText('The sheet is confirmed, so it no longer takes your answers.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Download|Reopen|Sheet history|My team is reviewed/ })).not.toBeInTheDocument();
  });
});

describe('differences after the confirmation', () => {
  /** Employee 1 is found to have been absent on a confirmed day (against him). */
  async function changedDay(employee = 1, owner = false, extra: RequestHandler[] = []) {
    const setup = setUp({ owner, extra });
    await confirmNow(setup);
    setup.drop(employee, DAYS[2]!);
    return setup;
  }
  const choose = async (user: User, action: RegExp) => {
    await user.click(await screen.findByRole('button', { name: action }));
    return screen.findByRole('dialog');
  };

  it('a refused confirmation names the differences that wait, each a link to its line (T-0293)', async () => {
    let waiting: SheetDifference[] = [];
    const extra = http.post('*/v1/time/sheets/:entity/:month/confirm', ({ params }) =>
      params.month === THIS_MONTH
        ? HttpResponse.json({ error: { code: 'CONFLICT', message: '', request_id: null, details: [{ field: 'differences', code: 'ITEMS_OPEN' }, ...[...waiting.map(({ id }) => id), ...Array.from({ length: 11 }, (_, i) => `00000000-0000-4000-8000-0000000000${10 + i}`)].map((id) => ({ field: `difference:${id}`, code: 'ITEMS_OPEN' }))] } }, { status: 409 })
        : undefined,
    );
    const setup = await changedDay(1, false, [extra]);
    waiting = [await firstDifference(setup)];
    const refused = await sheetApi.confirm(setup.client, { ...KEY, month: THIS_MONTH }, { facts_key: 'x' });
    const ids = waitingDifferencesOf((refused.error as unknown as { error: { details: { field: string }[] } }).error.details);
    expect(ids).toHaveLength(12);
    renderScreen(<WaitingDifferences ids={ids} />, { client: setup.client, permissions: grantedPermissions([]), locale: 'en' });
    const list = within(await screen.findByRole('list', { name: 'Differences that wait' }));
    // What cannot be read is not named; what was not asked for is counted.
    expect(list.getAllByRole('link')).toHaveLength(1);
    expect(list.getByRole('link', { name: new RegExp(setup.name(1)) })).toHaveAttribute('href', `${TIME_PATHS.sheet(ENTITY, MONTH)}&difference=${waiting[0]!.id}`);
    expect(list.getByText('and 2 more differences')).toBeInTheDocument();
  });

  it('a link to a difference puts the focus on its line', async () => {
    const setup = await changedDay();
    setup.drop(2, DAYS[3]!);
    const all = (await sheetApi.differences(setup.client, ENTITY, { month: MONTH })).data!.items;
    expect(all).toHaveLength(2);
    window.history.replaceState(null, '', TIME_PATHS.sheet(ENTITY, MONTH, null, all[1]!.id));
    await open(setup);
    await waitFor(() => expect(document.activeElement?.closest('[data-difference]')).toHaveAttribute('data-difference', all[1]!.id));
  });

  it('lists was and now, and records one for the next salary, saying when it is paid', async () => {
    const setup = await changedDay();
    const { user } = await open(setup);
    expect(screen.getByText(/^1 change arrived after the confirmation\./)).toBeInTheDocument();
    const list = await screen.findByRole('list', { name: 'Changes after the confirmation' });
    expect(within(list).getByText('Was: Present · In 08:00 · Out 17:00')).toBeInTheDocument();
    expect(within(list).getByText('Now: Absent')).toBeInTheDocument();
    expect(within(list).getByText('Against the employee')).toBeInTheDocument();
    const dialog = await choose(user, new RegExp(`^Record for the ${inWords(THIS_MONTH)} salary: ${setup.name(1)}`));
    expect(within(dialog).getByText(/^The difference enters the .* pay run when it is calculated.*The employee gets a notice when that run is locked\./)).toBeInTheDocument();
    expect(within(dialog).getByText(/Check its legal basis/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: /^Record for the / }));
    expect(await screen.findByText(new RegExp(`^The difference is recorded for the ${inWords(THIS_MONTH)} salary: ${setup.name(1)}.*It enters when the run is calculated\\.$`))).toBeInTheDocument();
    expect(await screen.findByText('No differences with this status.')).toBeInTheDocument();
    await user.selectOptions(screen.getAllByRole('combobox', { name: 'Status' })[0]!, 'ADDED');
    expect(await screen.findByText(`Recorded for the ${inWords(THIS_MONTH)} salary. If it is worth an amount, the payslip of that salary shows it.`)).toBeInTheDocument();
    expect(setup.sheet.differences[0]).toMatchObject({ status: 'ADDED', added_to_month: THIS_MONTH });
  });

  it.each([
    ['Do not count', 'IGNORED', /^The difference is not counted: /],
    ['Settled outside payroll', 'SETTLED_OUTSIDE', /^Saved as settled outside payroll: /],
  ] as const)('%s needs a reason', async (label, status, saved) => {
    const setup = await changedDay();
    const { user } = await open(setup);
    const dialog = await choose(user, new RegExp(`^${label}: `));
    await user.click(within(dialog).getByRole('button', { name: label }));
    expect(within(dialog).getByText('Write the reason.')).toBeInTheDocument();
    expect(posts(setup, '/decide')).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed with him');
    await user.click(within(dialog).getByRole('button', { name: label }));
    expect(await screen.findByText(saved)).toBeInTheDocument();
    expect(setup.sheet.differences[0]).toMatchObject({ status, reason: 'Agreed with him' });
  });

  it('asks how many overtime minutes are accepted, and why not all', async () => {
    const setup = setUp();
    await confirmNow(setup);
    setup.punch(1, DAYS[2]!, '19:00', 'OUT');
    const { user } = await open(setup);
    const dialog = await choose(user, /^Record for the /);
    const submit = within(dialog).getByRole('button', { name: /^Record for the / });
    await user.click(submit);
    expect(within(dialog).getByText('Enter a whole number from 0 to 120.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Accepted overtime minutes/), '٦٠');
    await user.click(submit);
    expect(within(dialog).getByText('Write why not all minutes are accepted.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reason/), 'One hour was assigned');
    await user.click(submit);
    expect(await screen.findByText(/^The difference is recorded /)).toBeInTheDocument();
    expect(posts(setup, '/decide').at(-1)!.body).toMatchObject({ action: 'ADD', accepted_minutes: 60, reason: 'One hour was assigned' });
  });

  /** Employee 1 worked two hours more on a day, HR refused them, the month was confirmed, then one hour was approved. */
  async function approvedLater() {
    const setup = setUp();
    setup.punch(1, DAYS[2]!, '19:00', 'OUT');
    const items = await sheetApi.items(setup.client, KEY, { type: 'OVERTIME' });
    const day = items.data!.items[0]!;
    await sheetApi.decide(setup.client, KEY, [
      { employee_id: day.employee.id, work_date: day.work_date, decision: 'REFUSED', facts_key: day.facts_key, reason: 'Not assigned' },
    ]);
    await confirmNow(setup);
    const row = storeOvertimeRequest(setup.time, setup.people.employees[1]!, { work_date: DAYS[2]!, minutes: 60, reason: 'Stock count' }, 120);
    row.status = 'APPROVED';
    return setup;
  }

  it('an overtime request approved after the confirmation: its offer is proposed and needs no reason (T-0207)', async () => {
    const setup = await approvedLater();
    const { user } = await open(setup);
    const list = await screen.findByRole('list', { name: 'Changes after the confirmation' });
    expect(within(list).getByText('An overtime request was approved or taken back')).toBeInTheDocument();
    expect(within(list).getByText(/approved overtime request 1 hour$/)).toBeInTheDocument();
    const dialog = await choose(user, /^Record for the /);
    expect(within(dialog).getByLabelText(/Accepted overtime minutes/)).toHaveValue('60');
    expect(within(dialog).getByText(/^From 0 to 120 minutes\. A request approved 60 minutes, and 60 is proposed/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: /^Record for the / }));
    expect(await screen.findByText(/^The difference is recorded /)).toBeInTheDocument();
    expect(posts(setup, '/decide').at(-1)!.body).toEqual({ action: 'ADD', facts_key: expect.any(String), accepted_minutes: 60 });
  });

  it('accepting more than the request approved needs a reason (T-0207)', async () => {
    const setup = await approvedLater();
    const { user } = await open(setup);
    const dialog = await choose(user, /^Record for the /);
    await user.clear(within(dialog).getByLabelText(/Accepted overtime minutes/));
    await user.type(within(dialog).getByLabelText(/Accepted overtime minutes/), '120');
    await user.click(within(dialog).getByRole('button', { name: /^Record for the / }));
    expect(within(dialog).getByText('Write why more than the request approved is accepted.')).toBeInTheDocument();
    expect(posts(setup, '/decide')).toHaveLength(0);
  });

  it('nobody but the account owner settles his own day', async () => {
    const setup = await changedDay(0);
    await open(setup);
    expect(await screen.findByText('This is your own day. A colleague with access or the account owner decides it.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^(Record for|Do not count|Settled outside)/ })).not.toBeInTheDocument();
  });

  it('the account owner settles his own day, reads that it is his own, and it is shown as his decision', async () => {
    const setup = await changedDay(0, true);
    const { user } = await open(setup);
    const own = /^This is your own record\. You may decide it as the account owner/;
    expect(await screen.findByText(own)).toBeInTheDocument();
    const dialog = await choose(user, /^Do not count: /);
    expect(within(dialog).getByText(own)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reason/), 'He was at a client');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await screen.findByText(/^The difference is not counted: /)).toBeInTheDocument();
    expect(setup.sheet.differences[0]).toMatchObject({ status: 'IGNORED', reason: 'He was at a client' });
    await user.selectOptions(screen.getAllByRole('combobox', { name: 'Status' })[0]!, 'IGNORED');
    expect(await screen.findByText(new RegExp(`^The account owner's decision on his own record: ${setup.name(0)}, `))).toBeInTheDocument();
  });

  it('an owner who is the only sheet manager can close the next month after his own difference', async () => {
    const setup = await changedDay(0, true);
    at(THIS_MONTH);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Do not count: / }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Reason/), 'He was at a client');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    await screen.findByText(/^The difference is not counted: /);
    expect((await sheetApi.get(setup.client, { entity: ENTITY, month: THIS_MONTH, group: null })).data!.differences.earlier).toBe(0);
  });

  it('someone who does not manage sheets sees them and decides nothing', async () => {
    const setup = await changedDay();
    await open(setup, { permissions: MANAGER });
    expect(await screen.findByText('Now: Absent')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^(Record for|Do not count|Settled outside)/ })).not.toBeInTheDocument();
  });

  it('offers no recording while no later sheet is open', async () => {
    const setup = await changedDay();
    setup.sheet.payRuns.set(`${ENTITY}|${THIS_MONTH}`, 'LOCKED');
    await open(setup);
    expect(await screen.findByText(/^No later month has an open sheet/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Record for/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Do not count: / })).toBeInTheDocument();
  });

  it.each([
    ['RECOVERY_OFF', (setup: Setup): void => void (setup.sheet.policy.difference_recovery = 'OFF'), /the company chose not to take back/],
    ['PAYROLL_BUSY', (setup: Setup): void => void (setup.sheet.payrollBusy = true), /is being processed/],
    ['NO_OPEN_SHEET', (setup: Setup): void => void setup.sheet.payRuns.set(`${ENTITY}|${THIS_MONTH}`, 'SENT'), /^No later month has an open sheet/],
    [
      'NOT_ON_SHEET',
      // He left at the end of the confirmed month.
      (setup: Setup): void => void (setup.time.employees.find((row) => row.id === setup.people.employees[1]!.id)!.end_date = addDays(`${THIS_MONTH}-01`, -1)),
      /is not on the sheet of the next salary/,
    ],
    ['OWN_RECORD', (setup: Setup): void => void (setup.sheet.me = setup.people.employees[1]!.id), /^This is your own day\. You cannot decide it/],
  ] as const)('shows a refused recording with what to do: %s', async (_, change, words) => {
    const setup = await changedDay();
    const { user } = await open(setup);
    const dialog = await choose(user, /^Record for the /);
    change(setup);
    await user.click(within(dialog).getByRole('button', { name: /^Record for the / }));
    expect(await within(dialog).findByText(words)).toBeInTheDocument();
    expect(setup.sheet.differences[0]!.status).toBe('PENDING');
  });

  it('shows the new day when it changed while the dialog was open, and saves only after another look', async () => {
    const setup = await changedDay();
    const { user } = await open(setup);
    const dialog = await choose(user, /^Do not count: /);
    setup.punch(1, DAYS[2]!, '09:00', 'IN');
    setup.punch(1, DAYS[2]!, '17:00', 'OUT');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await within(dialog).findByText(/^This day changed after you opened it\. It is now: Present · In 09:00/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Reason/)).toHaveValue('Agreed');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await screen.findByText(/^The difference is not counted: /)).toBeInTheDocument();
  });

  it('reads the one difference after the day changed, however many wait', async () => {
    const setup = await changedDay();
    const { user } = await open(setup);
    const dialog = await choose(user, /^Do not count: /);
    const { id } = setup.sheet.differences[0]!;
    setup.punch(1, DAYS[2]!, '09:00', 'IN');
    setup.punch(1, DAYS[2]!, '17:00', 'OUT');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed');
    const lists = setup.seen.filter((call) => call.path === '/v1/time/sheet-differences').length;
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    await within(dialog).findByText(/^This day changed after you opened it/);
    expect(setup.seen.filter((call) => call.method === 'GET' && call.path === `/v1/time/sheet-differences/${id}`)).toHaveLength(1);
    expect(setup.seen.filter((call) => call.path === '/v1/time/sheet-differences')).toHaveLength(lists);
  });

  it('says that it is gone when it can no longer be read after the day changed', async () => {
    const setup = await changedDay(1, false, [
      http.get('*/v1/time/sheet-differences/:id', () =>
        HttpResponse.json({ error: { code: 'NOT_FOUND', message: '', request_id: null, details: [] } }, { status: 404 }),
      ),
    ]);
    const { user } = await open(setup);
    const dialog = await choose(user, /^Do not count: /);
    setup.punch(1, DAYS[2]!, '09:00', 'IN');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await screen.findByText('This difference no longer waits for a decision. The list is updated.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('closes the dialog when a colleague was faster, and when the day went back', async () => {
    const setup = await changedDay();
    const { user } = await open(setup);
    let dialog = await choose(user, /^Do not count: /);
    const row = await firstDifference(setup);
    await sheetApi.decideDifference(setup.client, row.id, { action: 'IGNORE', reason: 'Earlier', facts_key: row.facts_key });
    await user.type(within(dialog).getByLabelText(/Reason/), 'Later');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await screen.findByText('This difference was decided a moment ago. The list is updated.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(setup.sheet.differences[0]!.reason).toBe('Earlier');

    setup.drop(2, DAYS[3]!);
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    await user.click(await screen.findByRole('button', { name: 'Refresh' }));
    dialog = await choose(user, /^Do not count: /);
    setup.punch(2, DAYS[3]!, '08:00', 'IN');
    setup.punch(2, DAYS[3]!, '17:00', 'OUT');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(setup.sheet.differences.at(-1)!.status).toBe('VOID');
  });

  it('says so when the sheet was reopened while the dialog was open', async () => {
    const setup = await changedDay();
    const { user } = await open(setup);
    const dialog = await choose(user, /^Do not count: /);
    await sheetApi.reopen(setup.client, KEY, 'A late correction');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Agreed');
    await user.click(within(dialog).getByRole('button', { name: 'Do not count' }));
    expect(await screen.findByText(/^The sheet of this day was reopened/)).toBeInTheDocument();
    expect(await screen.findByText('Open · reopened')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('stops the next month until it is decided there', async () => {
    const setup = await changedDay();
    at(THIS_MONTH);
    const { user } = await open(setup);
    const dialog = await ask(user);
    expect(await within(dialog).findByText('1 difference from an earlier month waits for a decision.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Show the differences' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Differences from earlier months (1)' })).toHaveFocus());
    expect(await screen.findByText('Now: Absent')).toBeInTheDocument();
  });

  it('a settled difference refuses the reopening, with the way that is left', async () => {
    const setup = await changedDay();
    const row = await firstDifference(setup);
    await sheetApi.decideDifference(setup.client, row.id, { action: 'ADD', facts_key: row.facts_key });
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Reopen the sheet' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Why you reopen it/), 'A late correction');
    await user.click(within(dialog).getByRole('button', { name: 'Reopen the sheet' }));
    expect(await within(dialog).findByText(/would count the effect twice/)).toBeInTheDocument();
  });
});

describe('my own month', () => {
  const mine = async (setup: Setup, permissions = grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.timeCorrectionSubmit])) => {
    window.history.replaceState(null, '', `/time/attendance?month=${MONTH}`);
    const view = renderScreen(<AttendanceCalendarPage />, { client: setup.client, permissions, locale: 'en' });
    return { ...view, section: await screen.findByRole('region', { name: 'My monthly sheet' }) };
  };

  it('lists the days to check with a way to ask for a correction', async () => {
    const setup = setUp();
    setup.drop(0, DAYS[2]!);
    const { user, section } = await mine(setup);
    expect(within(section).getByText(/is not confirmed yet\. Check your days/)).toBeInTheDocument();
    await user.click(within(section).getByRole('button', { name: /^Request a correction: / }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog.querySelector('input[name="work_date"]')).toHaveValue(DAYS[2]);
    expect(within(dialog).queryByText(/sheet is confirmed/)).not.toBeInTheDocument();
  });

  it('shows the confirmed totals and says that a late request is reviewed', async () => {
    const setup = setUp();
    setup.drop(0, DAYS[2]!, 'OUT');
    await confirmNow(setup);
    const { user, section } = await mine(setup);
    expect(within(section).getByText(/^This month's sheet was confirmed on /)).toBeInTheDocument();
    expect(within(section).queryByText(/your pay/)).toBeNull();
    expect(within(section).getByRole('heading', { name: 'Your confirmed totals' })).toBeInTheDocument();
    await user.click(within(section).getByRole('button', { name: /^Request a correction: / }));
    expect(within(await screen.findByRole('dialog')).getByText(/the difference is reviewed for a later salary/)).toBeInTheDocument();
  });

  it('exempt from deductions: what was found is there and costs nothing, also in the confirmed totals (T-0284)', async () => {
    const setup = setUp();
    setup.time.deductionExempt = (id) => id === setup.people.employees[0]!.id;
    setup.drop(0, DAYS[2]!);
    await confirmNow(setup);
    const { section } = await mine(setup);
    const days = within(section).getByRole('list', { name: 'Days with nothing deducted for attendance' });
    expect(within(days).getByRole('listitem')).toHaveTextContent(/Absence/);
    expect(within(section).queryByRole('heading', { name: 'Days to check' })).toBeNull();
    expect(within(section).getByText('Days exempt from deductions').nextElementSibling).toHaveTextContent(/^\d+$/);
    expect(within(section).getByText(/found on the exempt days are in the numbers above/)).toBeInTheDocument();
    expect(within(section).queryByRole('button', { name: /^Request a correction: / })).toBeNull();
  });

  it('leaves the rest of the page in place when it cannot be read', async () => {
    const failing = http.get('*/v1/me/attendance-months/:month', () =>
      HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 }),
    );
    const setup = setUp({ extra: [failing] });
    window.history.replaceState(null, '', `/time/attendance?month=${MONTH}`);
    renderScreen(<AttendanceCalendarPage />, { client: setup.client, permissions: grantedPermissions([PERMISSION.timeAttendanceRead]), locale: 'en' });
    expect(await screen.findByText(/The state of your sheet could not be shown/)).toBeInTheDocument();
    expect(await screen.findByRole('table')).toBeInTheDocument();
  });
});
