import {
  DEFAULT_LOCALE,
  DEFAULT_NAMESPACE,
  NAMESPACES,
  directionOf,
  isSupportedLocale,
  resources,
  type Locale,
} from '@datropix/i18n';
import i18next, { type i18n as I18nInstance } from 'i18next';
import { initReactI18next } from 'react-i18next';
import { setAppName } from './pageTitle';

export const LOCALE_STORAGE_KEY = 'datropix.locale';

function readStoredLocale(): Locale {
  try {
    const stored = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    return isSupportedLocale(stored) ? stored : DEFAULT_LOCALE;
  } catch {
    return DEFAULT_LOCALE;
  }
}

function storeLocale(locale: Locale): void {
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Storage unavailable (private mode / blocked): the choice simply lasts for this page only.
  }
}

/** Keeps <html lang/dir> and the tab title in sync with the active language. */
export function applyDocumentLocale(locale: Locale, title: string): void {
  const root = document.documentElement;
  root.lang = locale;
  root.dir = directionOf(locale);
  setAppName(title);
}

/** Creates an isolated i18next instance (one per app; tests create their own). */
export function createI18n(): I18nInstance {
  const instance = i18next.createInstance();
  instance.on('languageChanged', (language) => {
    if (!isSupportedLocale(language)) return;
    storeLocale(language);
    applyDocumentLocale(language, instance.t('app.productName'));
  });
  void instance.use(initReactI18next).init({
    resources,
    lng: readStoredLocale(),
    fallbackLng: DEFAULT_LOCALE,
    ns: [...NAMESPACES],
    defaultNS: DEFAULT_NAMESPACE,
    interpolation: { escapeValue: false },
    initAsync: false,
  });
  return instance;
}

export function currentLocale(instance: I18nInstance): Locale {
  return isSupportedLocale(instance.language) ? instance.language : DEFAULT_LOCALE;
}
