import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { createFilesDb, createFilesHandlers, type FilesDb, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_NOTICE_VERSION, type PrehireDb, createPrehireDb, createPrehireHandlers, joinSpace, openSpace } from '@/mocks/prehireHandlers';
import { renderScreen } from '@/test/fakeApi';
import { testSession } from '@/test/apiStub';
import type { PrehireSection } from './prehireApi';
import { PrehireSpacePage } from './PrehireSpacePage';

// T-0264 S1 + S3, the new hire's side: his own space only, the privacy notice first, then his form step by step
// (spec ux/19): each save sends the whole form with the version, the review checks the real papers, then the send.
vi.setConfig({ testTimeout: 60_000 });

const DRAFT = '0f100000-0000-4000-8000-0000000000aa';

function setup({
  sections = ['PERSONAL', 'EMERGENCY_CONTACTS'],
  accepted = false,
  papers = [],
  prepare,
  extra = [],
}: {
  sections?: PrehireSection[];
  accepted?: boolean;
  papers?: PrehireDb['form']['papers'];
  prepare?: (db: PrehireDb, files: FilesDb) => void;
  extra?: RequestHandler[];
} = {}) {
  const files = createFilesDb({ checks: 0 });
  const db = createPrehireDb({ draftIds: () => [DRAFT], files, today: '2026-12-26' });
  db.form.papers = papers;
  const entry = openSpace(db, DRAFT, 'new.hire@example.com', sections);
  joinSpace(db, entry.space.id);
  if (accepted) Object.assign(entry.space, { privacy_accepted_version: MOCK_NOTICE_VERSION, privacy_accepted_at: '2026-12-26T09:00:00Z' });
  prepare?.(db, files);
  const seen: string[] = [];
  const spy = http.all('*', ({ request }) => {
    seen.push(`${request.method} ${new URL(request.url).pathname}`);
    return undefined;
  });
  const handlers = [spy, ...extra, ...createPrehireHandlers(db), ...createFilesHandlers(files)];
  return { db, files, entry, seen, handlers, client: createMockApiClient(handlers) };
}

function openSpacePage(options: Parameters<typeof setup>[0] & { locale?: 'ar' | 'en' } = {}) {
  const made = setup(options);
  return { ...made, ...renderScreen(<PrehireSpacePage />, { client: made.client, locale: options.locale ?? 'ar' }) };
}

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
  window.history.replaceState(null, '', '/');
});

describe('a pre-hire session', () => {
  it('opens only his space, from any address, without the app menu, and asks no other route', async () => {
    const made = setup();
    const handlers: RequestHandler[] = [
      http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_kind: 'PREHIRE', memberships: [{ ...testSession().memberships[0]!, role_codes: [] }] }))),
      ...made.handlers,
    ];
    window.history.replaceState(null, '', '/people/employees?tab=x');
    const i18n = createI18n();
    render(
      <AppProviders i18n={i18n} apiClient={createMockApiClient(handlers)}>
        <App />
      </AppProviders>,
    );
    expect(await screen.findByRole('heading', { level: 1, name: 'ملفي قبل المباشرة' }, { timeout: 8000 })).toBeInTheDocument();
    expect(window.location.pathname).toBe('/prehire');
    expect(screen.queryByTestId('side-nav')).not.toBeInTheDocument();
    expect(screen.queryByRole('navigation', { name: 'القائمة الرئيسية' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /تسجيل الخروج/ })).toBeInTheDocument();
    expect(screen.getByText('شركة تجريبية')).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    // Everything it asked is on the server's pre-hire allow list (`PREHIRE_ALLOWED`): his space, his files, sign-in.
    await waitFor(() => expect(made.seen).toContain('GET /v1/prehire/me'));
    for (const line of made.seen) expect(line).toMatch(/^(GET|POST|PUT|DELETE) \/v1\/(prehire\/me|files|auth\/)/);
  });

  it('asks before signing out while his form holds unsaved entries (u800-6)', async () => {
    const made = setup({ accepted: true, prepare: (db) => (db.spaces[0]!.data = { first_name_ar: 'ريم' }) });
    const handlers: RequestHandler[] = [
      http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_kind: 'PREHIRE', memberships: [{ ...testSession().memberships[0]!, role_codes: [] }] }))),
      http.post('*/v1/auth/logout', () => new HttpResponse(null, { status: 204 })),
      ...made.handlers,
    ];
    window.history.replaceState(null, '', '/prehire');
    const user = userEvent.setup();
    render(
      <AppProviders i18n={createI18n()} apiClient={createMockApiClient(handlers)}>
        <App />
      </AppProviders>,
    );
    await user.type(await screen.findByLabelText(/^الاسم الأول \(بالعربية\)/, {}, { timeout: 8000 }), ' سعيد');
    await user.click(screen.getByRole('button', { name: /تسجيل الخروج/ }));
    const asking = within(await screen.findByRole('dialog', { name: 'لديك تغييرات غير محفوظة.' }));
    await user.click(asking.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(made.seen).not.toContain('POST /v1/auth/logout');
    expect(screen.getByLabelText(/^الاسم الأول \(بالعربية\)/)).toHaveValue('ريم سعيد');

    await user.click(screen.getByRole('button', { name: /تسجيل الخروج/ }));
    const again = within(await screen.findByRole('dialog', { name: 'لديك تغييرات غير محفوظة.' }));
    await user.click(again.getByRole('button', { name: 'تسجيل الخروج' }));
    await waitFor(() => expect(made.seen).toContain('POST /v1/auth/logout'));
  });

  it('keeps a member session on the normal app (a member has no /prehire page)', async () => {
    window.history.replaceState(null, '', '/prehire');
    render(
      <AppProviders i18n={createI18n()} apiClient={createMockApiClient([http.get('*/v1/auth/session', () => HttpResponse.json(testSession()))])}>
        <App />
      </AppProviders>,
    );
    expect(await screen.findByTestId('side-nav', {}, { timeout: 8000 })).toBeInTheDocument();
    expect(window.location.pathname).toBe('/prehire');
  });
});

const puts = (seen: readonly string[]) => seen.filter((line) => line === 'PUT /v1/prehire/me/submission').length;
const stepHeading = (name: string) => screen.getByRole('heading', { level: 2, name });
const RETURNED = { reason: 'Please add your second name as on the passport.', returned_at: '2026-12-26T12:00:00Z' };

describe('his own space', () => {
  it('shows the privacy notice with its version first and records the acceptance', async () => {
    const { user, entry } = openSpacePage();
    expect(await screen.findByRole('heading', { name: 'إشعار الخصوصية' })).toBeInTheDocument();
    expect(screen.getByText(MOCK_NOTICE_VERSION)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'حفظ ومتابعة' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'متابعة' }));
    expect(await screen.findByText('ضع علامة على أنك قرأت الإشعار لتتابع.')).toBeInTheDocument();
    expect(entry.space.privacy_accepted_version).toBeNull();

    await user.click(screen.getByRole('checkbox', { name: 'قرأت إشعار الخصوصية' }));
    await user.click(screen.getByRole('button', { name: 'متابعة' }));
    // Nothing saved yet: the start screen, with what the company asks.
    expect(await screen.findByRole('heading', { name: 'ما تطلبه الشركة منك' })).toHaveFocus();
    expect(screen.getByText('الهوية والتواصل')).toBeInTheDocument();
    expect(entry.space.privacy_accepted_version).toBe(MOCK_NOTICE_VERSION);
    expect(entry.space.privacy_accepted_at).not.toBeNull();
  });

  it('names the company that collects his data in the notice (u731-1)', async () => {
    const holder: { db?: PrehireDb } = {};
    const named = http.get('*/v1/prehire/me', () => {
      const entry = holder.db!.spaces[0]!;
      return HttpResponse.json({ space: entry.space, data: entry.data, company_name_ar: 'شركة النخيل التجريبية', company_name_en: 'Palm Test Co.' });
    });
    const made = openSpacePage({ extra: [named], locale: 'en' });
    holder.db = made.db;
    expect(await screen.findByText('Palm Test Co., the company that invited you to join it, through the HR system it uses.')).toBeInTheDocument();
  });

  it('walks the steps, saving the whole form at each, adds an emergency contact and sends from the review (English)', async () => {
    const { user, entry, seen } = openSpacePage({ accepted: true, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'What the company asks of you' })).toBeInTheDocument();
    // Only the parts HR asked for, PERSONAL in two steps.
    expect(screen.queryByText('Bank account')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Start' }));
    expect(await screen.findByText('Step 1 of 4')).toBeInTheDocument();
    await waitFor(() => expect(stepHeading('Name')).toHaveFocus());
    expect(window.location.search).toBe('?step=names');
    // The first step has no Previous.
    expect(screen.queryByRole('button', { name: 'Previous' })).not.toBeInTheDocument();

    await user.type(screen.getByLabelText(/^First name \(Arabic\)/), 'ريم');
    await user.type(screen.getByLabelText(/^Family name \(Arabic\)/), 'النموذجي');
    await user.type(screen.getByLabelText(/^First name \(English\)/), 'Reem');
    await user.type(screen.getByLabelText(/^Family name \(English\)/), 'Alnamuthaji');
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('ID and contact')).toHaveFocus());
    expect(screen.getByText('Step 2 of 4')).toBeInTheDocument();
    expect(puts(seen)).toBe(1);
    expect(entry.data).toEqual({ first_name_ar: 'ريم', family_name_ar: 'النموذجي', first_name_en: 'Reem', family_name_en: 'Alnamuthaji' });

    await user.selectOptions(screen.getByLabelText(/^Nationality/), 'SAU');
    await user.selectOptions(screen.getByLabelText(/^Gender/), 'FEMALE');
    fireEvent.change(screen.getByLabelText(/^Date of birth/), { target: { value: '1999-04-01' } });
    await user.type(screen.getByLabelText(/^National ID number/), '1000007001');
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('Emergency contacts')).toHaveFocus());
    // Each save sends the whole form: the names are still there.
    expect(entry.data).toMatchObject({ first_name_ar: 'ريم', gender: 'FEMALE', national_id: '1000007001' });

    await user.click(screen.getByRole('button', { name: 'Add a contact' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add emergency contact' }));
    await user.type(dialog.getByLabelText(/^Name/), 'Sara');
    await user.selectOptions(dialog.getByLabelText(/^Relation to the employee/), 'SIBLING');
    await user.type(dialog.getByLabelText(/^Phone number/), '0501234567');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Sara')).toBeInTheDocument();
    // The list dialog gives focus back to the button that opened it.
    await waitFor(() => expect(screen.getByRole('button', { name: 'Add a contact' })).toHaveFocus());
    expect(screen.getByText('You have unsaved changes.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('Review and send')).toHaveFocus());
    expect(puts(seen)).toBe(3);
    const names = within(screen.getByRole('region', { name: 'Name' }));
    expect(names.getByText('Complete')).toBeInTheDocument();
    expect(names.getByText('Reem')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'ID and contact' })).getByText('Female')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const confirm = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(confirm.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('heading', { name: 'Your file was sent' })).toBeInTheDocument();
    expect(entry.space.status).toBe('SUBMITTED');
    // Three saves, then the send itself counts; walking to the review added no save.
    expect(entry.space.version).toBe(4);
    expect(entry.data).toMatchObject({
      birth_date: { gregorian: '1999-04-01', hijri: null, calendar_source: 'GREGORIAN' },
      emergency_contacts: [{ name: 'Sara', relationship: 'SIBLING', phone: '0501234567', second_phone: null, call_order: 1 }],
    });
  });

  it('saves only when something changed; Previous sends nothing and keeps what he typed; Back returns to the step before', async () => {
    const { user, seen } = openSpacePage({ accepted: true, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await user.type(await screen.findByLabelText(/^First name \(Arabic\)/), 'ريم');
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('ID and contact')).toHaveFocus());
    expect(puts(seen)).toBe(1);

    await user.type(screen.getByLabelText(/^Mobile number/), '0501234567');
    await user.click(screen.getByRole('button', { name: 'Previous' }));
    await waitFor(() => expect(stepHeading('Name')).toHaveFocus());
    expect(puts(seen)).toBe(1);
    expect(screen.getByLabelText(/^First name \(Arabic\)/)).toHaveValue('ريم');
    expect(screen.getByText('You have unsaved changes.')).toBeInTheDocument();

    // The phone's Back: the step seen before.
    act(() => window.history.back());
    await waitFor(() => expect(stepHeading('ID and contact')).toBeInTheDocument());
    expect(screen.getByLabelText(/^Mobile number/)).toHaveValue('0501234567');
    act(() => window.history.back());
    await waitFor(() => expect(stepHeading('Name')).toBeInTheDocument());
    expect(puts(seen)).toBe(1);

    // Nothing changed since the last save on this step but the mobile: one save, then none.
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('ID and contact')).toHaveFocus());
    expect(puts(seen)).toBe(2);
    await user.click(screen.getByRole('button', { name: 'Previous' }));
    await user.click(await screen.findByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('ID and contact')).toHaveFocus());
    expect(puts(seen)).toBe(2);

    // Save and finish later: stays, and says how to come back.
    await user.type(screen.getByLabelText(/^Passport number/), 'A1234567');
    await user.click(screen.getByRole('button', { name: 'Save and finish later' }));
    expect(await screen.findByText('Saved. To come back later, sign in the same way you did now.')).toBeInTheDocument();
    expect(stepHeading('ID and contact')).toBeInTheDocument();
    expect(puts(seen)).toBe(3);
  });

  it('refuses a save with a format problem in another step, names it and opens it on the field', async () => {
    const { user, seen } = openSpacePage({ accepted: true, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await user.click(await screen.findByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('ID and contact')).toHaveFocus());
    await user.type(screen.getByLabelText(/^National ID number/), '123');
    await user.click(screen.getByRole('button', { name: 'Previous' }));
    await user.type(await screen.findByLabelText(/^First name \(Arabic\)/), 'ريم');
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));

    expect(await screen.findByText('Nothing was saved: the step “ID and contact” has a value that is not accepted.')).toBeInTheDocument();
    expect(stepHeading('Name')).toBeInTheDocument();
    expect(puts(seen)).toBe(0);
    await user.click(screen.getByRole('link', { name: 'Open “ID and contact”' }));
    await waitFor(() => expect(screen.getByLabelText(/^National ID number/)).toHaveFocus());
    expect(screen.getByLabelText(/^National ID number/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('lists what is still missing on the review; its link opens the step on that field and saving goes back to the review', async () => {
    const { user, entry } = openSpacePage({ accepted: true, locale: 'en', prepare: (db) => (db.spaces[0]!.data = { first_name_ar: 'ريم' }) });
    // Something saved: no start screen, straight to the first step still to fill.
    expect(await screen.findByText('Step 1 of 4')).toBeInTheDocument();
    await user.click(screen.getByText('All steps'));
    await user.click(screen.getByRole('link', { name: /^Review and send/ }));
    await waitFor(() => expect(stepHeading('Review and send')).toHaveFocus());
    // Send is never disabled: it says what is missing instead.
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    expect(await screen.findByText('Before sending, complete or correct the following:')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Name' })).getAllByText('Required, empty').length).toBeGreaterThan(0);

    await user.click(screen.getByRole('link', { name: 'Name: Family name (Arabic)' }));
    await waitFor(() => expect(screen.getByLabelText(/^Family name \(Arabic\)/)).toHaveFocus());
    await user.type(screen.getByLabelText(/^Family name \(Arabic\)/), 'النموذجي');
    await user.click(screen.getByRole('button', { name: 'Save and return to review' }));
    await waitFor(() => expect(stepHeading('Review and send')).toHaveFocus());
    expect(entry.data).toMatchObject({ first_name_ar: 'ريم', family_name_ar: 'النموذجي' });
  });

  it('opens the start screen with HR’s reason when the file was sent back, and its button opens the review', async () => {
    const { user } = openSpacePage({
      accepted: true,
      locale: 'en',
      prepare: (db) => {
        const entry = db.spaces[0]!;
        entry.data = { first_name_ar: 'ريم' };
        entry.returned = RETURNED;
        entry.space.returned_at = RETURNED.returned_at;
      },
    });
    const note = within(await screen.findByRole('region', { name: 'HR sent your file back' }));
    expect(note.getByText(RETURNED.reason)).toBeInTheDocument();
    expect(screen.getAllByText('Something required is still empty').length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'Review my file' }));
    await waitFor(() => expect(stepHeading('Review and send')).toHaveFocus());
    expect(screen.getByText(RETURNED.reason)).toBeVisible();
    // On a data step the note is folded under the progress line.
    await user.click(screen.getByRole('button', { name: 'Edit: Name' }));
    await waitFor(() => expect(stepHeading('Name')).toHaveFocus());
    expect(screen.getByText("HR's note when the file was sent back")).toBeInTheDocument();
  });

  it('resumes at the first step still to fill when he comes back', async () => {
    openSpacePage({ accepted: true, locale: 'en', prepare: (db) => (db.spaces[0]!.data = { first_name_ar: 'ريم', family_name_ar: 'النموذجي', first_name_en: 'Reem', family_name_en: 'Alnamuthaji' }) });
    expect(await screen.findByText('Step 2 of 4')).toBeInTheDocument();
    expect(window.location.search).toBe('?step=identity');
  });

  it('says when his file was saved elsewhere and loads it again', async () => {
    const { user, entry } = openSpacePage({ accepted: true, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await user.type(await screen.findByLabelText(/^First name \(Arabic\)/), 'ريم');
    // Another tab saved meanwhile.
    Object.assign(entry.space, { version: 4 });
    entry.data = { first_name_ar: 'رنا' };
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    expect(await screen.findByText(/Your file was saved elsewhere meanwhile/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    await waitFor(() => expect(screen.getByLabelText(/^First name \(Arabic\)/)).toHaveValue('رنا'));
  });

  it('checks the real papers before sending, and sends once a file of the required one passed the check', async () => {
    const { user, entry, files } = openSpacePage({
      accepted: true,
      locale: 'en',
      sections: ['PAPERS'],
      papers: [{ name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true }],
    });
    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await waitFor(() => expect(stepHeading('Documents')).toHaveFocus());
    expect(await screen.findByText('Copy of the ID')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Save and continue' }));
    await waitFor(() => expect(stepHeading('Review and send')).toHaveFocus());
    expect(screen.getByText('No accepted file yet')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    expect(await screen.findByRole('link', { name: 'Documents: Copy of the ID' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(entry.space.status).toBe('OPEN');

    // A file still being checked: the review says so and can read the state again.
    const file = seedFile(files, 'prehire_paper', entry.space.papers[0]!.id, { name: 'id-copy.pdf', status: 'QUARANTINED' });
    files.files.at(-1)!.checksLeft = 99;
    await user.click(screen.getByRole('button', { name: 'Edit: Documents' }));
    await user.click(await screen.findByRole('button', { name: 'Save and return to review' }));
    expect(await screen.findByText('Being checked')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    expect(
      await screen.findByRole('link', { name: 'Documents: Copy of the ID — still being checked; wait a little, then press Refresh document status.' }),
    ).toBeInTheDocument();
    file.status = 'CLEAN';
    await user.click(screen.getByRole('button', { name: 'Refresh document status' }));
    expect(await screen.findByText('Uploaded and checked')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const confirm = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(confirm.getByRole('button', { name: 'Back' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Send my file to HR' })).toHaveFocus());
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const again = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(again.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('heading', { name: 'Your file was sent' })).toBeInTheDocument();
  });

  it('says there is nothing to fill once his access ended', async () => {
    openSpacePage({ prepare: (db) => (db.me = null) });
    expect(await screen.findByRole('heading', { name: 'لا يوجد ما تعبّئه هنا' })).toBeInTheDocument();
  });

  it('renders the steps in Arabic, labels every field and writes numbers left to right', async () => {
    const { user } = openSpacePage({ accepted: true });
    await user.click(await screen.findByRole('button', { name: 'ابدأ' }));
    expect(await screen.findByText('الخطوة 1 من 4')).toBeInTheDocument();
    expect(stepHeading('الاسم')).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    for (const input of screen.getAllByRole('textbox')) expect(input).toHaveAccessibleName();
    expect(screen.getByRole('button', { name: 'حفظ ومتابعة' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'حفظ والإكمال لاحقًا' })).toBeInTheDocument();

    await user.click(screen.getByText('كل الخطوات'));
    expect(screen.getByRole('link', { name: /^الاسم/ })).toHaveAttribute('aria-current', 'step');
    await user.click(screen.getByRole('link', { name: /^الهوية والتواصل/ }));
    await waitFor(() => expect(stepHeading('الهوية والتواصل')).toHaveFocus());
    expect(screen.getByLabelText(/^رقم الهوية الوطنية/)).toHaveAttribute('dir', 'ltr');
  });
});
