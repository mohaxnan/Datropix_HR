import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { healthyApiClient } from '@/test/apiStub';
import { App } from './App';
import { LOCALE_STORAGE_KEY, createI18n } from './i18n';
import { AppProviders } from './providers';

type User = ReturnType<typeof userEvent.setup>;

/** Renders the app with a signed-in session and waits for the shell (it shows once the session loaded). */
async function renderApp() {
  const i18n = createI18n();
  const user = userEvent.setup();
  render(
    <AppProviders i18n={i18n} apiClient={healthyApiClient()}>
      <App />
    </AppProviders>,
  );
  await screen.findByTestId('side-nav');
  // The top-bar menus load right after the shell (layout/deferredControls): wait until each is in place.
  await waitFor(() => expect(document.querySelector('[data-slot="control-placeholder"]')).toBeNull());
  return { i18n, user };
}

/** The language trigger is found by its visible text, exactly as a speech-input user would say it. */
function languageButton(visibleLabel: string) {
  return screen.getByRole('button', { name: new RegExp(visibleLabel) });
}

async function switchLanguage(user: User, currentLabel: string, target: string) {
  await user.click(languageButton(currentLabel));
  const menu = await screen.findByRole('menu');
  await user.click(within(menu).getByRole('menuitemradio', { name: target }));
}

describe('App shell — Arabic first', () => {
  it('renders Arabic RTL by default (page chunk is lazy-loaded)', async () => {
    await renderApp();
    expect(document.documentElement).toHaveAttribute('lang', 'ar');
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    // The first test pays the cold import of the lazy page chunk: allow it more than the 1 s default.
    expect(await screen.findByRole('heading', { level: 1 }, { timeout: 4000 })).toHaveTextContent('اليوم');
    expect(screen.getByRole('navigation', { name: 'القائمة الرئيسية' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'تخطَّ إلى المحتوى الرئيسي' })).toHaveAttribute('href', '#main-content');
    expect(document.title).toBe('Datropix HR');
  });

  it('places the side nav before the content so it sits at inline-start (right in RTL)', async () => {
    await renderApp();
    const sideNav = screen.getByTestId('side-nav');
    const main = screen.getByRole('main');
    expect(sideNav.compareDocumentPosition(main) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(sideNav.className).toContain('border-e');
  });

  it('toggles to English LTR and persists the choice', async () => {
    const { user } = await renderApp();
    await switchLanguage(user, 'العربية', 'English');

    expect(document.documentElement).toHaveAttribute('lang', 'en');
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    expect(await screen.findByRole('heading', { level: 1 })).toHaveTextContent('Today');
    expect(window.localStorage.getItem(LOCALE_STORAGE_KEY)).toBe('en');
  });

  it('restores a stored English choice on start and can switch back to Arabic', async () => {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, 'en');
    const { user } = await renderApp();
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');

    await switchLanguage(user, 'English', 'العربية');
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    expect(await screen.findByRole('heading', { level: 1 })).toHaveTextContent('اليوم');
  });

  it('shows the API connection status in the top bar (T-0026)', async () => {
    await renderApp();
    const status = await screen.findByText('متصل');
    expect(status.closest('[role="status"]')).toHaveTextContent('حالة الاتصال بالنظام: متصل');
  });

  it('ignores an unsupported stored locale and falls back to Arabic', async () => {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, 'fr');
    await renderApp();
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });

  it('gives nav links one style with a visible focus ring and marks the current page', async () => {
    await renderApp();
    const home = within(screen.getByTestId('side-nav')).getByRole('link', { name: 'الرئيسية' });
    expect(home).toHaveAttribute('aria-current', 'page');
    expect(home.className).toMatch(/focus-visible:ring-2/);
    expect(home.className).toMatch(/focus-visible:ring-ring/);
  });
});

describe('Language menu (UX review findings 2 + 3)', () => {
  it('accessible name contains the visible label (WCAG 2.5.3): "اللغة: العربية"', async () => {
    await renderApp();
    const trigger = languageButton('العربية');
    expect(trigger).not.toHaveAttribute('aria-label');
    expect(trigger).toHaveAccessibleName('اللغة: العربية');
  });

  it('accessible name follows the language: "Language: English"', async () => {
    const { user } = await renderApp();
    await switchLanguage(user, 'العربية', 'English');
    expect(languageButton('English')).toHaveAccessibleName('Language: English');
  });

  it('opens with dir="rtl" and logical item spacing', async () => {
    const { user } = await renderApp();
    await user.click(languageButton('العربية'));
    const menu = await screen.findByRole('menu');

    expect(menu).toHaveAttribute('dir', 'rtl');
    const arabicItem = within(menu).getByRole('menuitemradio', { name: 'العربية' });
    expect(arabicItem).toHaveAttribute('aria-checked', 'true');
    expect(arabicItem.className).toMatch(/\bps-8\b/);
    expect(arabicItem.className).toMatch(/\bpe-2\b/);
  });

  it('follows the language: dir="ltr" after switching to English', async () => {
    const { user } = await renderApp();
    await switchLanguage(user, 'العربية', 'English');
    await user.click(languageButton('English'));
    expect(await screen.findByRole('menu')).toHaveAttribute('dir', 'ltr');
  });

  it('keyboard: the highlighted item gets a ring, not only a faint tint; Escape closes', async () => {
    const { user } = await renderApp();
    languageButton('العربية').focus();
    await user.keyboard('{Enter}');
    const menu = await screen.findByRole('menu');
    await user.keyboard('{ArrowDown}');

    const highlighted = menu.querySelector('[data-highlighted]');
    expect(highlighted).not.toBeNull();
    expect(highlighted).toHaveFocus();
    expect(highlighted?.className).toMatch(/data-highlighted:ring-2/);
    expect(highlighted?.className).toMatch(/data-highlighted:ring-ring/);

    await user.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});

describe('Mobile navigation drawer (UX review finding 1)', () => {
  function menuButton(name: string) {
    return screen.getByRole('button', { name });
  }

  it('has a menu button for small screens / 200% zoom, wired with aria-expanded + aria-controls', async () => {
    await renderApp();
    const button = menuButton('القائمة');
    expect(button.className).toMatch(/\bmd:hidden\b/);
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(button).toHaveAttribute('aria-haspopup', 'dialog');
  });

  it('opens a drawer at the inline-start edge (right in Arabic) with the same nav', async () => {
    const { user } = await renderApp();
    await user.click(menuButton('القائمة'));

    const drawer = await screen.findByRole('dialog', { name: 'Datropix HR' });
    // While the modal drawer is open the rest of the page is aria-hidden, hence `hidden: true`.
    const trigger = screen.getByRole('button', { name: 'القائمة', hidden: true });
    expect(trigger).toHaveAttribute('aria-expanded', 'true');
    expect(trigger).toHaveAttribute('aria-controls', drawer.id);
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    expect(drawer.className).toMatch(/\bstart-0\b/);
    expect(drawer.className).not.toMatch(/\b(left|right)-0\b/);
    expect(within(drawer).getByRole('navigation', { name: 'القائمة الرئيسية' })).toBeInTheDocument();
  });

  it("shows today's date (Hijri · Gregorian) at the top of the drawer, before the links (T-0060)", async () => {
    const { user } = await renderApp();
    await user.click(menuButton('القائمة'));
    const drawer = await screen.findByRole('dialog', { name: 'Datropix HR' });
    const date = within(drawer).getByTestId('today-date-menu');
    expect(date).toHaveTextContent(/^تاريخ اليوم: /);
    expect(date.querySelector('time')?.getAttribute('dateTime')).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    const nav = within(drawer).getByRole('navigation', { name: 'القائمة الرئيسية' });
    expect(date.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('closes on Escape and returns focus to the menu button', async () => {
    const { user } = await renderApp();
    await user.click(menuButton('القائمة'));
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(menuButton('القائمة')).toHaveFocus();
  });

  it('closes when a nav item is chosen and via its labelled close button', async () => {
    const { user } = await renderApp();
    await user.click(menuButton('القائمة'));
    let drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('link', { name: 'الرئيسية' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    await user.click(menuButton('القائمة'));
    drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('button', { name: 'إغلاق' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('in English the drawer is LTR (start edge = left) and labelled in English', async () => {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, 'en');
    const { user } = await renderApp();
    await user.click(menuButton('Menu'));
    const drawer = await screen.findByRole('dialog');
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    expect(drawer.className).toMatch(/\bstart-0\b/);
    expect(within(drawer).getByRole('button', { name: 'Close' })).toBeInTheDocument();
  });
});
