import { LAZY_NAMESPACES, NAMESPACES, type Locale } from '@datropix/i18n';
import { cleanup, render, screen } from '@testing-library/react';
import { Suspense, lazy } from 'react';
import { I18nextProvider } from 'react-i18next';
import { afterEach, describe, expect, it } from 'vitest';
import { createI18n } from './i18n';

// T-0134: a module namespace is not in the shell bundle; it arrives with the module's lazy chunk and is
// registered (synchronously) by the module's `use<Module>Translation` hook on that chunk's first render.
// So the first thing a user sees after the loading state is translated text — never a raw key.
const MeTitle = lazy(async () => {
  const { useMeTranslation } = await import('@/modules/me/useMeTranslation');
  function MeTitleProbe() {
    const { t } = useMeTranslation();
    return <h1>{t('home.title')}</h1>;
  }
  return { default: MeTitleProbe };
});

afterEach(cleanup);

describe('lazy module namespace (me)', () => {
  it('is not part of the shell namespaces', () => {
    expect(NAMESPACES).not.toContain('me');
    expect(LAZY_NAMESPACES).toContain('me');
  });

  it.each<[Locale, string]>([
    ['ar', 'صفحتي'],
    ['en', 'My page'],
  ])('renders translated text in %s on the first render after the chunk loads', async (locale, title) => {
    const i18n = createI18n();
    await i18n.changeLanguage(locale);

    render(
      <I18nextProvider i18n={i18n}>
        <Suspense fallback={<p>loading</p>}>
          <MeTitle />
        </Suspense>
      </I18nextProvider>,
    );

    expect(await screen.findByRole('heading', { level: 1 })).toHaveTextContent(title);
    expect(screen.queryByText('home.title')).toBeNull();
    expect(i18n.hasResourceBundle(locale, 'me')).toBe(true);
  });
});
