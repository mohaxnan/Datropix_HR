import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { newDraft } from '@/mocks/draftHandlers';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, type PeopleDb, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createPrehireDb, createPrehireHandlers, joinSpace, openSpace, submitSpace } from '@/mocks/prehireHandlers';
import { DraftRoutePage } from '@/modules/people/drafts/DraftRoutePage';
import { renderScreen } from '@/test/fakeApi';
import type { PrehireData, PrehireSection } from './prehireApi';
import { HirePapers } from './HirePapers';
import { PrehireSpacePage } from './PrehireSpacePage';

// T-0264 S2: HR reviews the file a new hire sent, section by section; sends it back with a reason; publishes it.
vi.setConfig({ testTimeout: 60_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.personalRead, PERMISSION.personalWrite]);
const HR_NO_PERSONAL_WRITE = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.personalRead]);

const SENT: PrehireData = {
  first_name_ar: 'سالم',
  family_name_ar: 'التجريبي',
  first_name_en: 'Salem',
  family_name_en: 'Altajribi',
  nationality: 'SAU',
  gender: 'MALE',
  birth_date: { gregorian: '1996-03-10', hijri: null, calendar_source: 'GREGORIAN' },
  iban: 'SA0380000000608010167519',
  emergency_contacts: [{ name: 'جهة تجريبية', relationship: 'SIBLING', phone: '0500000001', call_order: 1 }],
};

function setup({
  sections = ['PERSONAL', 'BANK'],
  submitted = true,
  prepare,
  extra = [],
}: { sections?: PrehireSection[]; submitted?: boolean; prepare?: (db: PeopleDb) => void; extra?: RequestHandler[] } = {}) {
  const db = createPeopleDb({ count: 4 });
  db.drafts.drafts.push(
    newDraft(db, { step: 'check', employee_code: 'N-501', first_name_ar: 'سالم', hire_date: '2027-01-10', legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id }),
  );
  const draftId = db.drafts.drafts[0]!.id;
  db.prehire = createPrehireDb({ draftIds: () => db.drafts.drafts.map(({ id }) => id), today: db.today });
  const entry = openSpace(db.prehire, draftId, 'new.hire@example.com', sections);
  joinSpace(db.prehire, entry.space.id);
  if (submitted) submitSpace(db.prehire, entry.space.id, Object.fromEntries(Object.entries(SENT).filter(([code]) => entry.space.fields.some((field) => field.code === code))));
  prepare?.(db);
  return { db, draftId, entry, client: createMockApiClient([...extra, ...createPeopleHandlers(db)]) };
}

function openReview(options: Parameters<typeof setup>[0] & { locale?: 'ar' | 'en'; permissions?: typeof HR } = {}) {
  const made = setup(options);
  window.history.replaceState(null, '', `/people/employee-drafts/${made.draftId}/review`);
  const view = renderScreen(<DraftRoutePage />, { client: made.client, permissions: options.permissions ?? HR, locale: options.locale ?? 'ar' });
  return { ...made, ...view };
}

const region = (name: string) => within(screen.getByRole('region', { name }));

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
});

describe('reviewing a sent file (Arabic)', () => {
  it('accepts one part, corrects another with HR values, and publishes into the employee file', async () => {
    const { user, db } = openReview();
    expect(await screen.findByRole('heading', { level: 1, name: 'مراجعة ملف الموظف الجديد' })).toBeInTheDocument();
    const personal = region('البيانات الشخصية');
    expect(personal.getByText('Salem')).toBeInTheDocument();
    // The draft has an Arabic first name already: the same value, said once.
    expect(personal.getAllByText('مثل المسودة.').length).toBeGreaterThan(0);
    expect(personal.getByText('لم يُقبل بعد')).toBeInTheDocument();
    await user.click(personal.getByRole('button', { name: 'قبول: البيانات الشخصية' }));
    expect(await screen.findByText('قُبل قسم البيانات الشخصية.')).toBeInTheDocument();
    expect(personal.getByText('مقبول')).toBeInTheDocument();

    const bank = region('الحساب البنكي');
    await user.click(bank.getByRole('button', { name: 'تصحيح القيم: الحساب البنكي' }));
    const iban = bank.getByLabelText(/رقم الآيبان لحساب الراتب/);
    await user.clear(iban);
    await user.type(iban, 'SA4420000001234567891234');
    await user.click(bank.getByRole('button', { name: 'حفظ وقبول' }));
    expect(await screen.findByText('حُفظت قيمك في قسم الحساب البنكي وقُبل.')).toBeInTheDocument();
    expect(bank.getByText('مقبول بتعديل الموارد البشرية')).toBeInTheDocument();
    expect(bank.getByText('عدّلته الموارد البشرية.')).toBeInTheDocument();
    expect(bank.getByText('SA0380000000608010167519')).toBeInTheDocument();
    expect(screen.getByText('2 من 2')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'النشر في ملف الموظف' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'النشر في ملف الموظف' }));
    expect(await dialog.findByText('new.hire@example.com')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'نشر' }));
    expect(await dialog.findByText('اختر ما يحدث لدخوله.')).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: /يبقى دخوله ويُربط بملفه/ }));
    await user.click(dialog.getByRole('button', { name: 'نشر' }));

    await waitFor(() => expect(db.prehire!.published).toHaveLength(1));
    const [published] = db.prehire!.published;
    expect(published).toMatchObject({ sections: ['PERSONAL', 'BANK'], left_out: [], sign_in: 'LINK' });
    const employee = db.employees.find((one) => one.id === published!.employee)!;
    expect(employee).toMatchObject({ employee_code: 'N-501', first_name_en: 'Salem', family_name_ar: 'التجريبي', gender: 'MALE', iban: 'SA4420000001234567891234' });
    expect(db.drafts.drafts).toHaveLength(0);
    expect(db.prehire!.spaces[0]!.space.status).toBe('HIRED');
    expect(window.location.pathname).toBe(`/people/employees/${employee.id}`);
  });

  it('leaves a part that was not accepted out of the employee file', async () => {
    const { user, db } = openReview({ sections: ['PERSONAL', 'BANK'] });
    await user.click(await screen.findByRole('button', { name: 'قبول: البيانات الشخصية' }));
    await screen.findByText('قُبل قسم البيانات الشخصية.');
    await user.click(screen.getByRole('button', { name: 'النشر في ملف الموظف' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'النشر في ملف الموظف' }));
    expect(dialog.getByText('لا يُكتب (لم يُقبل)')).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: /إنهاء دخوله/ }));
    await user.click(dialog.getByRole('button', { name: 'نشر' }));
    await waitFor(() => expect(db.prehire!.published).toHaveLength(1));
    expect(db.prehire!.published[0]).toMatchObject({ sections: ['PERSONAL'], left_out: ['BANK'], sign_in: 'DROP' });
    expect(db.employees.find((one) => one.id === db.prehire!.published[0]!.employee)!.iban).toBeNull();
  });

  it('names what the draft still lacks when publishing is refused like finishing it', async () => {
    const { user } = openReview({ prepare: (db) => delete db.drafts.drafts[0]!.data.hire_date });
    await user.click(await screen.findByRole('button', { name: 'قبول: البيانات الشخصية' }));
    await screen.findByText('قُبل قسم البيانات الشخصية.');
    await user.click(screen.getByRole('button', { name: 'النشر في ملف الموظف' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'النشر في ملف الموظف' }));
    await user.click(dialog.getByRole('radio', { name: /إنهاء دخوله/ }));
    await user.click(dialog.getByRole('button', { name: 'نشر' }));
    expect(await dialog.findByText('تنقص المسودة هذه الحقول قبل أن يصبح موظفًا:')).toBeInTheDocument();
    expect(dialog.getByRole('link', { name: 'افتح المسودة لإكمالها' })).toBeInTheDocument();
  });

  it('closes the dialog and offers to load again when the draft was saved meanwhile', async () => {
    const { user, db } = openReview();
    await screen.findByRole('heading', { level: 1, name: 'مراجعة ملف الموظف الجديد' });
    db.drafts.drafts[0]!.version += 1;
    await user.click(screen.getByRole('button', { name: 'النشر في ملف الموظف' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'النشر في ملف الموظف' }));
    await user.click(dialog.getByRole('radio', { name: /إنهاء دخوله/ }));
    await user.click(dialog.getByRole('button', { name: 'نشر' }));
    expect(await screen.findByText('حُفظت المسودة في الأثناء. حمّل المراجعة من جديد لتنشر بآخر ما في المسودة.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'النشر في ملف الموظف' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'تحميل من جديد' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'النشر في ملف الموظف' })).toBeEnabled());
  });

  it('says he has not sent it yet while he fills it', async () => {
    openReview({ submitted: false });
    expect(await screen.findByText('لم يرسل ملفه بعد')).toBeInTheDocument();
    expect(screen.getAllByRole('link', { name: 'العودة إلى المسودة' }).length).toBeGreaterThan(0);
  });
});

describe('sending a file back (English)', () => {
  it('needs a reason, opens his space again, and he reads the reason there', async () => {
    const { user, db, draftId, entry } = openReview({ locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Accept: Personal details' }));
    await screen.findByText('Personal details accepted.');
    await user.click(screen.getByRole('button', { name: 'Send back to him' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Send the file back to him' }));
    expect(dialog.getByText('Your acceptances and corrected values are dropped; you review the file again when he sends it.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Send back' }));
    expect(await dialog.findByText('Write what he should change.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/What he should change/), 'Please add your second name as on the passport.');
    await user.click(dialog.getByRole('button', { name: 'Send back' }));

    await waitFor(() => expect(window.location.pathname).toBe(`/people/employee-drafts/${draftId}`));
    expect(entry.space.status).toBe('OPEN');
    expect(entry.space.returned_at).not.toBeNull();
    expect(entry.review).toEqual({ accepted: [], edited: [], edits: {} });

    // His side: the same mock, his session.
    db.prehire!.me = entry.space.id;
    const own = renderScreen(<PrehireSpacePage />, { client: createMockApiClient(createPrehireHandlers(db.prehire!)), locale: 'en' });
    const note = within(await screen.findByRole('region', { name: 'HR sent your file back' }));
    expect(note.getByText('Please add your second name as on the passport.')).toBeInTheDocument();
    own.unmount();
  });
});

describe('rights on a review', () => {
  it('says that personal data needs its read right when the review is refused for a form with private fields', async () => {
    openReview({
      locale: 'en',
      sections: ['PERSONAL', 'EMERGENCY_CONTACTS'],
      extra: [http.get('*/v1/people/employee-drafts/:id/prehire/review', () => errorBody(403, 'FORBIDDEN'))],
    });
    expect(await screen.findByText('This file holds personal data')).toBeInTheDocument();
    expect(screen.getByText(/Reviewing it needs the right to read personal data/)).toBeInTheDocument();
  });

  it('says who reviews it when the reader may not edit the whole company', async () => {
    openReview({
      locale: 'en',
      extra: [
        http.get('*/v1/people/employee-drafts/:id/prehire/review', () => errorBody(403, 'FORBIDDEN')),
        http.get('*/v1/people/employee-drafts/:id/prehire', () => errorBody(403, 'FORBIDDEN')),
      ],
    });
    expect(await screen.findByText('You cannot review this file')).toBeInTheDocument();
  });

  it('keeps personal parts read-only and publishing closed without the personal write right', async () => {
    const { user } = openReview({ locale: 'en', sections: ['PERSONAL', 'EMERGENCY_CONTACTS'], permissions: HR_NO_PERSONAL_WRITE });
    const contacts = within(await screen.findByRole('region', { name: 'Emergency contacts' }));
    expect(contacts.queryByRole('button', { name: /^Correct the values/ })).not.toBeInTheDocument();
    expect(contacts.getByText('Correcting this part needs the right to change personal data.')).toBeInTheDocument();
    await user.click(contacts.getByRole('button', { name: 'Accept: Emergency contacts' }));
    expect(await screen.findByText(/Publishing or correcting personal data/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Publish to the employee file' })).toBeDisabled();
  });

  it('shows no review actions to a reader without the employee write right', async () => {
    openReview({ locale: 'en', permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.personalRead]) });
    expect(await screen.findByRole('heading', { level: 1, name: "Review of the new hire's file" })).toBeInTheDocument();
    await screen.findByText('Salem');
    expect(screen.queryByRole('button', { name: /^Accept/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Publish to the employee file' })).not.toBeInTheDocument();
  });
});

describe('the draft page once he joined', () => {
  it('leads its finish to the review instead of adding him there', async () => {
    const made = setup();
    window.history.replaceState(null, '', `/people/employee-drafts/${made.draftId}`);
    renderScreen(<DraftRoutePage />, { client: made.client, permissions: HR, locale: 'en' });
    const panel = within(await screen.findByRole('region', { name: 'The new hire fills his own file' }));
    expect(await panel.findByRole('link', { name: 'Review and publish his file' })).toHaveAttribute('href', `/people/employee-drafts/${made.draftId}/review`);
    expect(await screen.findByText('He sent his own file: review it and publish it to make him an employee.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add as employee' })).not.toBeInTheDocument();
  });

  it('says so when the server refuses a plain finish (409 JOINED)', async () => {
    // A reader the panel cannot tell (403), on a complete draft: only the server knows he joined.
    const made = setup({
      extra: [http.get('*/v1/people/employee-drafts/:id/prehire', () => errorBody(403, 'FORBIDDEN'))],
      prepare: (db) => Object.assign(db.drafts.drafts[0]!.data, { family_name_ar: 'التجريبي', first_name_en: 'Salem', family_name_en: 'Altajribi', nationality: 'SAU', gender: 'MALE', national_id: '1000007501' }),
    });
    window.history.replaceState(null, '', `/people/employee-drafts/${made.draftId}`);
    const { user } = renderScreen(<DraftRoutePage />, { client: made.client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add as employee' }));
    expect(await screen.findByRole('link', { name: 'Review and publish his file' })).toBeInTheDocument();
    expect(made.db.drafts.drafts).toHaveLength(1);
  });
});

describe('papers from the pre-hire file on the employee file', () => {
  it('lists them by name, and nothing when he brought none', async () => {
    const paper = { id: '0a650000-0000-4000-8000-000000000001', name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true, files: { usable: 1, being_checked: 0, refused: 0 } };
    const { client } = setup({
      extra: [
        http.get('*/v1/people/employees/:id/hire-papers', ({ params }) => HttpResponse.json({ items: params.id === 'with' ? [paper] : [] })),
        http.get('*/v1/files', () => HttpResponse.json({ items: [] })),
      ],
    });
    const first = renderScreen(<HirePapers employeeId="with" />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Papers from his pre-hire file' })).toBeInTheDocument();
    expect(await screen.findByText('Copy of the ID')).toBeInTheDocument();
    first.unmount();
    renderScreen(<HirePapers employeeId="without" />, { client, permissions: HR, locale: 'en' });
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'Papers from his pre-hire file' })).not.toBeInTheDocument());
  });
});
