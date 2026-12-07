import { SUPPORTED_LOCALES, isSupportedLocale } from '@datropix/i18n';
import { LanguagesIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { currentLocale } from '@/app/i18n';

/**
 * Language menu. The trigger's accessible name CONTAINS its visible text (WCAG 2.5.3):
 * "اللغة: العربية" — a visually hidden prefix, never an aria-label that replaces the label.
 * Kept as a menu (not a one-click toggle) because it shows the current choice and will host the
 * other per-user display preferences (calendar Hijri/Gregorian, T-0012) — design-system.md §4.
 */
export function LanguageSwitcher() {
  const { t, i18n } = useTranslation();
  const active = currentLocale(i18n);

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost">
          <LanguagesIcon aria-hidden="true" />
          <span>
            <span className="sr-only">{t('language.label')}:</span>{' '}
            <span lang={active}>{t(`language.${active}`)}</span>
          </span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuLabel>{t('language.label')}</DropdownMenuLabel>
        <DropdownMenuSeparator />
        <DropdownMenuRadioGroup
          value={active}
          onValueChange={(value) => {
            if (isSupportedLocale(value)) void i18n.changeLanguage(value);
          }}
        >
          {SUPPORTED_LOCALES.map((locale) => (
            <DropdownMenuRadioItem key={locale} value={locale} lang={locale}>
              {t(`language.${locale}`)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
