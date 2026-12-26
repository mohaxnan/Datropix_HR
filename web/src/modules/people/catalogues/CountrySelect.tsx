import { type ComponentProps, useMemo } from 'react';
import { Select } from '@/components/ui/field';
import { nationalityName, sortedNationalities } from '../nationalities';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { COMMON_COUNTRIES } from './areasModel';

/**
 * Country picker of an area (T-0249 S2): the value is the ISO 3166-1 alpha-3 code, the same list and names
 * as nationality (`i18n-iso-countries`). The near countries first, then every country by name. A native
 * select: keyboard type-ahead and screen readers work as everywhere else.
 */
export function CountrySelect({ value, ...props }: Omit<ComponentProps<'select'>, 'children'> & { value: string }) {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  const common: readonly string[] = COMMON_COUNTRIES;
  const all = useMemo(() => sortedNationalities(locale).filter((code) => !common.includes(code)), [locale, common]);
  const known = common.includes(value) || all.includes(value);
  return (
    <Select value={value} {...props}>
      <option value="">{t('form.choose')}</option>
      {/* A stored code the list does not know stays selectable instead of silently changing. */}
      {value && !known ? <option value={value}>{value}</option> : null}
      <optgroup label={t('area.countryCommon')}>
        {common.map((code) => (
          <option key={code} value={code}>
            {nationalityName(code, locale)}
          </option>
        ))}
      </optgroup>
      <optgroup label={t('area.countryAll')}>
        {all.map((code) => (
          <option key={code} value={code}>
            {nationalityName(code, locale)}
          </option>
        ))}
      </optgroup>
    </Select>
  );
}
