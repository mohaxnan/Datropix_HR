import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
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

// T-0264 S1, the new hire's side: his own space only, the privacy notice first, save with the version, papers, send.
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

describe('his own space', () => {
  it('shows the privacy notice with its version first and records the acceptance', async () => {
    const { user, entry } = openSpacePage();
    expect(await screen.findByRole('heading', { name: 'إشعار الخصوصية' })).toBeInTheDocument();
    expect(screen.getByText(MOCK_NOTICE_VERSION)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'حفظ' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'متابعة' }));
    expect(await screen.findByText('ضع علامة على أنك قرأت الإشعار لتتابع.')).toBeInTheDocument();
    expect(entry.space.privacy_accepted_version).toBeNull();

    await user.click(screen.getByRole('checkbox', { name: 'قرأت إشعار الخصوصية' }));
    await user.click(screen.getByRole('button', { name: 'متابعة' }));
    expect(await screen.findByRole('heading', { name: 'البيانات الشخصية' })).toBeInTheDocument();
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

  it('fills, saves with the version, adds an emergency contact and sends his file (English)', async () => {
    const { user, entry } = openSpacePage({ accepted: true, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Personal details' })).toBeInTheDocument();
    // Only the parts HR asked for.
    expect(screen.queryByRole('heading', { name: 'Bank account' })).not.toBeInTheDocument();

    await user.type(screen.getByLabelText(/^First name \(Arabic\)/), 'ريم');
    await user.type(screen.getByLabelText(/^National ID number/), '1000007001');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Saved. You can come back later.')).toBeInTheDocument();
    expect(entry.space.version).toBe(1);
    expect(entry.data).toEqual({ first_name_ar: 'ريم', national_id: '1000007001' });

    // Required fields first: the page says what is missing and sends nothing.
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    expect(await screen.findByText('Check the marked fields.')).toBeInTheDocument();
    expect(entry.space.status).toBe('OPEN');

    await user.type(screen.getByLabelText(/^Family name \(Arabic\)/), 'النموذجي');
    await user.type(screen.getByLabelText(/^First name \(English\)/), 'Reem');
    await user.type(screen.getByLabelText(/^Family name \(English\)/), 'Alnamuthaji');
    await user.selectOptions(screen.getByLabelText(/^Nationality/), 'SAU');
    await user.selectOptions(screen.getByLabelText(/^Gender/), 'FEMALE');
    fireEvent.change(screen.getByLabelText(/^Date of birth/), { target: { value: '1999-04-01' } });

    await user.click(screen.getByRole('button', { name: 'Add a contact' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add emergency contact' }));
    await user.type(dialog.getByLabelText(/^Name/), 'Sara');
    await user.selectOptions(dialog.getByLabelText(/^Relation to the employee/), 'SIBLING');
    await user.type(dialog.getByLabelText(/^Phone number/), '0501234567');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Sara')).toBeInTheDocument();
    expect(screen.getByText('You have unsaved changes.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const confirm = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(confirm.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('heading', { name: 'Your file was sent' })).toBeInTheDocument();
    expect(entry.space.status).toBe('SUBMITTED');
    // The unsaved contact is saved first (2), then the send itself counts (3).
    expect(entry.space.version).toBe(3);
    expect(entry.data).toMatchObject({
      gender: 'FEMALE',
      birth_date: { gregorian: '1999-04-01', hijri: null, calendar_source: 'GREGORIAN' },
      emergency_contacts: [{ name: 'Sara', relationship: 'SIBLING', phone: '0501234567', second_phone: null, call_order: 1 }],
    });
  });

  it('says when his file was saved elsewhere and loads it again', async () => {
    const { user, entry } = openSpacePage({ accepted: true, locale: 'en' });
    await user.type(await screen.findByLabelText(/^First name \(Arabic\)/), 'ريم');
    // Another tab saved meanwhile.
    Object.assign(entry.space, { version: 4 });
    entry.data = { first_name_ar: 'رنا' };
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/Your file was saved elsewhere meanwhile/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Load again' }));
    await waitFor(() => expect(screen.getByLabelText(/^First name \(Arabic\)/)).toHaveValue('رنا'));
  });

  it('refuses to send without a required paper, and sends once a file of it passed the check', async () => {
    const { user, entry, files } = openSpacePage({
      accepted: true,
      locale: 'en',
      sections: ['PAPERS'],
      papers: [{ name_ar: 'صورة الهوية', name_en: 'Copy of the ID', required: true }],
    });
    expect(await screen.findByRole('heading', { name: 'Documents' })).toBeInTheDocument();
    expect(await screen.findByText('Copy of the ID')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const confirm = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(confirm.getByRole('button', { name: 'Send' }));
    expect(await screen.findByText('Upload this document before sending.')).toBeInTheDocument();
    expect(entry.space.status).toBe('OPEN');

    seedFile(files, 'prehire_paper', entry.space.papers[0]!.id, { name: 'id-copy.pdf', status: 'CLEAN' });
    await user.click(screen.getByRole('button', { name: 'Send my file to HR' }));
    const again = within(await screen.findByRole('dialog', { name: 'Send your file?' }));
    await user.click(again.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('heading', { name: 'Your file was sent' })).toBeInTheDocument();
  });

  it('says there is nothing to fill once his access ended', async () => {
    openSpacePage({ prepare: (db) => (db.me = null) });
    expect(await screen.findByRole('heading', { name: 'لا يوجد ما تعبّئه هنا' })).toBeInTheDocument();
  });

  it('labels every field in Arabic and writes numbers left to right', async () => {
    openSpacePage({ accepted: true });
    expect(await screen.findByRole('heading', { name: 'البيانات الشخصية' })).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    for (const input of screen.getAllByRole('textbox')) expect(input).toHaveAccessibleName();
    expect(screen.getByLabelText(/^رقم الهوية الوطنية/)).toHaveAttribute('dir', 'ltr');
  });
});
