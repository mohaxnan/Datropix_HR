import { type ComponentProps, useMemo } from 'react';
import { Select } from '@/components/ui/field';
import { COMMON_NATIONALITIES, nationalityName, sortedNationalities } from './nationalities';
import { useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/**
 * Nationality picker: the common nationalities first, then every ISO 3166 country by name in the
 * active language. The value is the alpha-3 code. A native select: keyboard type-ahead and screen
 * readers work as everywhere else.
 */
export function NationalitySelect({
  value,
  emptyLabel,
  ...props
}: Omit<ComponentProps<'select'>, 'children'> & {
  value: string;
  /** What no choice means, where that is an answer (a filter: "All"). */
  emptyLabel?: string;
}) {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  const common: readonly string[] = COMMON_NATIONALITIES;
  const all = useMemo(() => sortedNationalities(locale).filter((code) => !common.includes(code)), [locale, common]);
  const known = common.includes(value) || all.includes(value);
  return (
    <Select value={value} {...props}>
      <option value="">{emptyLabel ?? t('form.choose')}</option>
      {/* A stored code the list does not know stays selectable instead of silently changing. */}
      {value && !known ? <option value={value}>{value}</option> : null}
      <optgroup label={t('nationality.common')}>
        {common.map((code) => (
          <option key={code} value={code}>
            {nationalityName(code, locale)}
          </option>
        ))}
      </optgroup>
      <optgroup label={t('nationality.all')}>
        {all.map((code) => (
          <option key={code} value={code}>
            {nationalityName(code, locale)}
          </option>
        ))}
      </optgroup>
    </Select>
  );
}
