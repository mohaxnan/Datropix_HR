import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeProfilePage } from '../EmployeeProfilePage';

const FILE = [PERMISSION.employeeRead, PERMISSION.employeeWrite];
const HR = grantedPermissions([...FILE, PERMISSION.personalRead, PERMISSION.personalWrite]);
const FILE_ONLY = grantedPermissions(FILE);
const FULL = employeeId(0);
const EMPTY = employeeId(2);
const ADD_CONTACT = 'Add work e-mail or phone';

function open(id: string, permissions: Permissions, { extra = [], locale = 'en' }: { extra?: RequestHandler[]; locale?: 'ar' | 'en' } = {}) {
  const db = createPeopleDb({ count: 6 });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  return { db, ...renderScreen(<EmployeeProfilePage id={id} />, { client, permissions, locale }) };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('the summary of the file', () => {
  it('adds the work contact above the tabs', async () => {
    const { user, db } = open(EMPTY, HR);
    await user.click(await screen.findByRole('button', { name: ADD_CONTACT }));
    const dialog = await screen.findByRole('dialog', { name: 'Contact at work' });
    await user.type(within(dialog).getByLabelText('Work e-mail'), 'ahmad@example.com');
    await user.type(within(dialog).getByLabelText('Extension'), '12');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('An extension needs a phone number.')).toBeInTheDocument();

    await user.type(within(dialog).getByLabelText('Work phone'), '٠١١ 000 0000');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('Another active employee has this e-mail.')).toBeInTheDocument();

    await user.clear(within(dialog).getByLabelText('Work e-mail'));
    await user.type(within(dialog).getByLabelText('Work e-mail'), 'Khalid@Example.com');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('link', { name: /khalid@example\.com/ })).toHaveAttribute('href', 'mailto:khalid@example.com');
    expect(db.file.contacts.get(EMPTY)).toEqual({
      work_email: 'khalid@example.com',
      work_phone: '0110000000',
      work_phone_extension: '12',
    });
    expect(screen.queryByRole('button', { name: ADD_CONTACT })).not.toBeInTheDocument();
  }, 30_000);

  it('leads to a section by what it holds, and opens no private part by itself', async () => {
    const { user, db } = open(FULL, HR, { locale: 'ar' });
    expect(await screen.findByText('كل البيانات الأساسية مسجّلة.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /جهات الطوارئ، والعائلة/ }));
    expect(await screen.findByText('••••••0000')).toBeInTheDocument();
    expect(screen.getByText('لا تُفتح إلا بطلبك', { exact: false })).toBeInTheDocument();
    expect(screen.queryByText('نورة المثالي')).not.toBeInTheDocument();
    expect(db.file.openings).toEqual([]);
  }, 30_000);
});

describe('private parts', () => {
  it('adds an emergency contact, changes the calling order and deletes; the part is opened once', async () => {
    const { user, db } = open(EMPTY, HR);
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    await user.click(screen.getByRole('button', { name: 'Show Who to call in an emergency' }));
    expect(await screen.findByText('No emergency contact yet.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Add emergency contact' }));
    let dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(dialog.getByLabelText(/^Name/)).toHaveFocus());
    await user.type(dialog.getByLabelText(/^Name/), 'Test Person');
    await user.selectOptions(dialog.getByLabelText(/Relation/), 'SIBLING');
    await user.type(dialog.getByLabelText(/^Phone number/), '+201000000001');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('link', { name: '+201000000001' })).toHaveAttribute('href', 'tel:+201000000001');
    expect(db.file.emergency.get(EMPTY)).toMatchObject([{ name: 'Test Person', call_order: 1, second_phone: null }]);

    await user.click(screen.getByRole('button', { name: 'Add emergency contact' }));
    dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByLabelText('Calling order')).toHaveValue('2');
    await user.type(dialog.getByLabelText(/^Name/), 'Second Person');
    await user.selectOptions(dialog.getByLabelText(/Relation/), 'FRIEND');
    await user.type(dialog.getByLabelText(/^Phone number/), '0500000009');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await user.click(await screen.findByRole('button', { name: 'Delete Test Person' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(screen.queryByText('Test Person')).not.toBeInTheDocument());
    expect(db.file.emergency.get(EMPTY)).toHaveLength(1);
    expect(db.file.openings).toEqual([{ employee: EMPTY, part: 'emergency' }]);
  }, 40_000);

  it('changes one part of the home data and sends the others back unchanged', async () => {
    const { user, db } = open(FULL, HR);
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    await user.click(screen.getByRole('button', { name: 'Show Home and private e-mail' }));
    expect(await screen.findByText('ABCD1234')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Edit Private e-mail' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.clear(dialog.getByLabelText('Private e-mail'));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('No private e-mail yet.')).toBeInTheDocument();
    expect(db.file.homes.get(FULL)).toMatchObject({ personal_email: null, national_address: { short_address: 'ABCD1234', city: 'الرياض' } });
  }, 30_000);

  it('a family member keeps a birth date whose day is not the one our calendar gives', async () => {
    const { user, db } = open(FULL, HR);
    const birth_date = { gregorian: '2019-08-30', hijri: '1441-01-01', calendar_source: 'HIJRI' } as const;
    const [first] = db.file.dependants.get(FULL)!;
    db.file.dependants.set(FULL, [{ ...first!, name: 'Test Child', birth_date }]);
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    await user.click(screen.getByRole('button', { name: 'Show Family' }));
    await user.click(await screen.findByRole('button', { name: 'Edit Test Child' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Name/), ' Second');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.file.dependants.get(FULL)).toMatchObject([{ name: 'Test Child Second', birth_date }]));
  }, 30_000);

  it('does not keep a family member without a reason', async () => {
    const { user, db } = open(EMPTY, HR);
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    await user.click(screen.getByRole('button', { name: 'Show Family' }));
    await user.click(await screen.findByRole('button', { name: 'Add family member' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Name/), 'Test Child');
    await user.selectOptions(dialog.getByLabelText(/Relation/), 'SON');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('Choose at least one reason.')).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: 'Medical insurance' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Kept for: Medical insurance')).toBeInTheDocument();
    expect(db.file.dependants.get(EMPTY)).toMatchObject([{ relationship: 'SON', purposes: ['MEDICAL_INSURANCE'], birth_date: null }]);
  }, 30_000);

  it('says "closed" without the right, and asks the server for nothing', async () => {
    const { user, db } = open(FULL, FILE_ONLY);
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    expect(screen.getAllByText(/This part is closed to you/)).toHaveLength(3);
    expect(screen.queryByRole('button', { name: /^Show/ })).not.toBeInTheDocument();
    expect(screen.queryByText('No emergency contact yet.')).not.toBeInTheDocument();
    expect(db.file.openings).toEqual([]);
  }, 20_000);

  it('says "closed" when the server refuses an opening', async () => {
    const denied = http.get('*/v1/people/employees/:id/home', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
    );
    const { user } = open(FULL, HR, { extra: [denied] });
    await user.click(await screen.findByRole('tab', { name: 'Personal' }));
    await user.click(screen.getByRole('button', { name: 'Show Home and private e-mail' }));
    expect(await screen.findByText(/This part is closed to you/)).toBeInTheDocument();
  }, 20_000);
});

describe('qualifications', () => {
  it('shows a licence about to end, and asks for an end date only where one exists', async () => {
    const { user, db } = open(FULL, HR);
    await user.click(await screen.findByRole('tab', { name: 'Qualifications' }));
    expect(await screen.findByText('Expires in 30 days')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Add qualification' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/Kind of qualification/), 'MASTER');
    expect(dialog.queryByLabelText('Ends on')).not.toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Subject or name/), 'Treasury');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Treasury', { selector: 'bdi' })).toBeInTheDocument();
    expect(db.file.qualifications.get(FULL)!.at(-1)).toMatchObject({ level: 'MASTER', subject: 'Treasury', expires_on: null, country: null });
  }, 30_000);

  it('offers no change to somebody who may only read', async () => {
    const { user } = open(EMPTY, grantedPermissions([PERMISSION.employeeRead]));
    await user.click(await screen.findByRole('tab', { name: 'Qualifications' }));
    expect(await screen.findByText('No qualifications recorded yet.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add qualification' })).not.toBeInTheDocument();
  }, 20_000);
});
