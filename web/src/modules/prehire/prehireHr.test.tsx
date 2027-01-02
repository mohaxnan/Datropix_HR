import { screen, waitFor, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Link } from '@/app/router';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { newDraft } from '@/mocks/draftHandlers';
import { errorBody } from '@/mocks/employeeFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createPrehireDb, joinSpace, openSpace } from '@/mocks/prehireHandlers';
import { DraftRoutePage } from '@/modules/people/drafts/DraftRoutePage';
import { SECTIONS } from '@/modules/settings/settingsSections';
import { renderScreen } from '@/test/fakeApi';
import { PrehireFormPage } from './PrehireFormPage';

// T-0264 S1, HR side: send a draft to its new hire (status, resend, cancel) and the company's new-hire form.
vi.setConfig({ testTimeout: 60_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);

function setup({ prepare, extra = [] }: { prepare?: (db: PeopleDb) => void; extra?: RequestHandler[] } = {}) {
  const db = createPeopleDb({ count: 6 });
  db.drafts.drafts.push(newDraft(db, { step: 'person', first_name_ar: 'ريم', family_name_ar: 'النموذجي', nationality: 'SAU' }));
  db.prehire = createPrehireDb({ draftIds: () => db.drafts.drafts.map(({ id }) => id), today: db.today });
  prepare?.(db);
  return { db, draftId: db.drafts.drafts[0]!.id, client: createMockApiClient([...extra, ...createPeopleHandlers(db)]) };
}

async function openDraft(options: Parameters<typeof setup>[0] & { locale?: 'ar' | 'en' } = {}) {
  const made = setup(options);
  window.history.replaceState(null, '', `/people/employee-drafts/${made.draftId}`);
  const view = renderScreen(<DraftRoutePage />, { client: made.client, permissions: HR, locale: options.locale ?? 'ar' });
  const panel = await screen.findByRole('region', { name: options.locale === 'en' ? 'The new hire fills his own file' : 'تعبئة الموظف الجديد لملفه' });
  return { ...made, ...view, panel: within(panel) };
}

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
});

describe('sending a draft to its new hire (Arabic)', () => {
  it('sends the chosen parts to an address, then sends a new link and cancels', async () => {
    const { user, db, panel } = await openDraft();
    expect(await panel.findByText('لم تُرسل الدعوة')).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'إرسال للموظف الجديد' }));

    const dialog = within(await screen.findByRole('dialog', { name: 'إرسال للموظف الجديد' }));
    // The built-in form has fields in every part but the papers: its list is empty.
    expect(await dialog.findByRole('checkbox', { name: /البيانات الشخصية/ })).toBeChecked();
    expect(dialog.getByRole('checkbox', { name: /المستندات/ })).toBeDisabled();
    expect(dialog.getByText('قائمة مستندات الشركة فارغة.')).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: /أفراد العائلة/ }));
    await user.click(dialog.getByRole('button', { name: 'إرسال الدعوة' }));
    expect(await dialog.findByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/بريده الإلكتروني/), 'New.Hire@Example.com');
    await user.click(dialog.getByRole('button', { name: 'إرسال الدعوة' }));

    expect(await panel.findByText('أُرسلت الدعوة إلى new.hire@example.com.')).toBeInTheDocument();
    expect(panel.getByText('لم يُفتح الرابط بعد')).toBeInTheDocument();
    expect(panel.getByText('new.hire@example.com')).toBeInTheDocument();
    const space = db.prehire!.spaces[0]!.space;
    expect(space.sections).toEqual(['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS', 'EDUCATION']);
    expect(space.fields.some((field) => field.code === 'dependants')).toBe(false);

    await user.click(panel.getByRole('button', { name: 'إرسال رابط جديد' }));
    const resend = within(await screen.findByRole('dialog', { name: 'إرسال رابط جديد' }));
    await user.click(resend.getByRole('button', { name: 'إرسال' }));
    expect(await panel.findByText('أُرسل رابط جديد، والرابط السابق لم يعد يعمل.')).toBeInTheDocument();
    expect(db.prehire!.invites.map((invite) => invite.state)).toEqual(['REVOKED', 'PENDING']);

    await user.click(panel.getByRole('button', { name: 'إلغاء الدعوة' }));
    const cancel = within(await screen.findByRole('dialog', { name: 'إلغاء الدعوة' }));
    expect(cancel.getByText('يتوقف الرابط فلا يمكن استخدامه.')).toBeInTheDocument();
    await user.click(cancel.getByRole('button', { name: 'إلغاء الدعوة' }));
    expect(await panel.findByText('أُلغيت الدعوة')).toBeInTheDocument();
    expect(space.status).toBe('CLOSED');
    expect(panel.getByRole('button', { name: 'إرسال مرة أخرى' })).toBeInTheDocument();
  });

  it('offers only cancel once he joined, and says his access ends', async () => {
    const { user, panel } = await openDraft({
      prepare: (db) => {
        const entry = openSpace(db.prehire!, db.drafts.drafts[0]!.id, 'new.hire@example.com', ['PERSONAL']);
        joinSpace(db.prehire!, entry.space.id);
      },
    });
    expect(await panel.findByText('يعبّئ بياناته')).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'إرسال رابط جديد' })).not.toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'تغيير البريد أو الأقسام' })).not.toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'إلغاء الدعوة' }));
    const cancel = within(await screen.findByRole('dialog', { name: 'إلغاء الدعوة' }));
    expect(cancel.getByText('ينتهي دخوله الآن. ما أدخله يبقى محفوظًا للموارد البشرية.')).toBeInTheDocument();
  });
});

describe('sending a draft to its new hire (English)', () => {
  it('names the refusals of the server', async () => {
    const { user, panel } = await openDraft({
      locale: 'en',
      prepare: (db) => db.prehire!.otherOpen.add('taken@example.com'),
    });
    await user.click(await panel.findByRole('button', { name: 'Send to the new hire' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Send to the new hire' }));
    await user.type(await dialog.findByLabelText(/His e-mail/), 'taken@example.com');
    await user.click(dialog.getByRole('button', { name: 'Send invitation' }));
    expect(
      await dialog.findByText('This e-mail has another open invitation in the company. Cancel it or wait until it ends, or use another e-mail.'),
    ).toBeInTheDocument();
  });

  it('tells a writer of only some employees who sends it, without failing the draft page', async () => {
    const { panel } = await openDraft({
      locale: 'en',
      extra: [http.get('*/v1/people/employee-drafts/:id/prehire', () => errorBody(403, 'FORBIDDEN'))],
    });
    expect(await panel.findByText('Sent by an HR user who may edit employee data for the whole company.')).toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'Steps' })).toBeInTheDocument();
  });
});

describe('the company new-hire form', () => {
  function openForm({ locale = 'en', extra = [] }: { locale?: 'ar' | 'en'; extra?: RequestHandler[] } = {}) {
    const made = setup({ extra });
    return { ...made, ...renderScreen(<PrehireFormPage />, { client: made.client, permissions: HR, locale }) };
  }

  it('is linked from the settings hub next to the employee fields, for a company-wide writer', () => {
    const links = SECTIONS.find((section) => section.section === 'ORG')!.links;
    const at = links.findIndex((link) => link.id === 'employee_fields');
    expect(links[at + 1]).toEqual({ id: 'prehire_form', href: '/people/prehire-form', needs: 'people.employee.write' });
  });

  it('asks and requires fields, keeps a paper list in order and saves it', async () => {
    const { user, db } = openForm();
    expect(await screen.findByText('This is the starting form; the company has not saved its own yet.')).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'Asked: Mobile number' }));
    await user.click(screen.getByRole('checkbox', { name: 'Required: IBAN of the salary account' }));
    expect(screen.getByRole('checkbox', { name: 'Asked: IBAN of the salary account' })).toBeChecked();

    await user.click(screen.getByRole('button', { name: 'Add document' }));
    await user.click(screen.getByRole('button', { name: 'Add document' }));
    await user.click(screen.getByRole('button', { name: 'Save form' }));
    expect(await screen.findByText('Check the marked fields before saving.')).toBeInTheDocument();

    const papers = within(screen.getByRole('list', { name: 'Documents' }));
    const [firstAr, secondAr] = papers.getAllByLabelText(/^Name in Arabic/);
    const [firstEn, secondEn] = papers.getAllByLabelText(/^Name in English/);
    await user.type(firstAr!, 'شهادة المؤهل');
    await user.type(firstEn!, 'Degree certificate');
    await user.type(secondAr!, 'صورة الهوية');
    await user.type(secondEn!, 'Copy of the ID');
    await user.click(papers.getAllByRole('checkbox', { name: /^Required/ })[1]!);
    await user.click(papers.getByRole('button', { name: 'Move Copy of the ID up' }));
    await user.click(screen.getByRole('button', { name: 'Save form' }));

    expect(await screen.findByText('Form saved. It is used for the next invitations.')).toBeInTheDocument();
    expect(db.prehire!.form.built_in).toBe(false);
    expect(db.prehire!.form.fields.some((field) => field.code === 'mobile')).toBe(false);
    expect(db.prehire!.form.fields.find((field) => field.code === 'iban')).toEqual({ code: 'iban', section: 'BANK', required: true });
    expect(db.prehire!.form.papers).toEqual([
      { name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true },
      { name_ar: 'شهادة المؤهل', name_en: 'Degree certificate', required: false },
    ]);
  });

  it('with documents asks before it is left only while something is not saved', async () => {
    window.history.replaceState(null, '', '/people/prehire-form');
    const made = setup({
      prepare: (db) => void (db.prehire!.form = { ...db.prehire!.form, built_in: false, papers: [{ name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true }] }),
    });
    const { user } = renderScreen(
      <>
        <PrehireFormPage />
        <Link href="/people/employees">Away</Link>
      </>,
      { client: made.client, permissions: HR, locale: 'en' },
    );
    const away = () => user.click(screen.getByRole('link', { name: 'Away' }));
    const name = async () => within(await screen.findByRole('list', { name: 'Documents' })).getByLabelText(/^Name in English/);
    await user.type(await name(), ' card');
    await away();
    await user.click(within(await screen.findByRole('dialog', { name: 'You have unsaved changes' })).getByRole('button', { name: 'Stay on the page' }));
    // Taken back: nothing is unsaved.
    for (let n = 0; n < 5; n += 1) await user.type(await name(), '{Backspace}');
    await away();
    await waitFor(() => expect(window.location.pathname).toBe('/people/employees'));
    expect(screen.queryByRole('dialog')).toBeNull();

    window.history.replaceState(null, '', '/people/prehire-form');
    await user.type(await name(), ' card');
    await user.click(screen.getByRole('button', { name: 'Save form' }));
    await screen.findByText('Form saved. It is used for the next invitations.');
    await away();
    await waitFor(() => expect(window.location.pathname).toBe('/people/employees'));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('an untouched form with documents is left without a question', async () => {
    window.history.replaceState(null, '', '/people/prehire-form');
    const made = setup({ prepare: (db) => void (db.prehire!.form = { ...db.prehire!.form, papers: [{ name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true }] }) });
    const { user } = renderScreen(
      <>
        <PrehireFormPage />
        <Link href="/people/employees">Away</Link>
      </>,
      { client: made.client, permissions: HR, locale: 'en' },
    );
    await screen.findByRole('list', { name: 'Documents' });
    await user.click(screen.getByRole('link', { name: 'Away' }));
    expect(window.location.pathname).toBe('/people/employees');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('refuses a form without any field, in Arabic', async () => {
    const { user } = openForm({ locale: 'ar' });
    await screen.findByRole('heading', { level: 1, name: 'نموذج الموظف الجديد' });
    for (const box of screen.getAllByRole('checkbox', { name: /^يُطلب/ })) if ((box as HTMLInputElement).checked) await user.click(box);
    await user.click(screen.getByRole('button', { name: 'حفظ النموذج' }));
    expect(await screen.findByText('اختر حقلًا واحدًا على الأقل.')).toBeInTheDocument();
  });

  it('shows the denied state to someone who may not change it', async () => {
    openForm({ extra: [http.get('*/v1/people/prehire-form', () => errorBody(403, 'FORBIDDEN'))] });
    expect(await screen.findByText('This form is changed by those who may edit employee data for the whole company.')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Save form' })).not.toBeInTheDocument());
  });
});
