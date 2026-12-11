import countries from 'i18n-iso-countries';
import arNames from 'i18n-iso-countries/langs/ar.json';
import enNames from 'i18n-iso-countries/langs/en.json';

/**
 * Nationality = ISO 3166-1 alpha-3 code (the contract stores e.g. `SAU`). Names in Arabic and English
 * come from `i18n-iso-countries` (MIT, ISO list + CLDR-based names); only the ar + en locales are loaded.
 */
countries.registerLocale(arNames);
countries.registerLocale(enNames);

export type NationalityLocale = 'ar' | 'en';

/** Shown first in the picker: the nationalities most common in Saudi payrolls. */
export const COMMON_NATIONALITIES = [
  'SAU',
  'EGY',
  'IND',
  'PAK',
  'BGD',
  'PHL',
  'YEM',
  'SDN',
  'JOR',
  'SYR',
  'NPL',
  'LKA',
  'IDN',
] as const;

/** Every alpha-3 code in the ISO list. */
export const ALL_NATIONALITIES: readonly string[] = Object.keys(countries.getAlpha3Codes());

export function isNationalityCode(code: string): boolean {
  return countries.isValid(code) && /^[A-Z]{3}$/.test(code);
}

/** `SAU` → "السعودية" / "Saudi Arabia"; an unknown code is returned as it is. */
export function nationalityName(code: string, locale: NationalityLocale): string {
  return countries.getName(code, locale, { select: 'official' }) ?? code;
}

/** All codes sorted by their name in `locale` (the picker's "all countries" group). */
export function sortedNationalities(locale: NationalityLocale): string[] {
  const collator = new Intl.Collator(locale);
  return [...ALL_NATIONALITIES].sort((a, b) => collator.compare(nationalityName(a, locale), nationalityName(b, locale)));
}

/**
 * Demonyms as HR files write them ("سعودي", "Egyptian") → alpha-3. Country names and codes are matched
 * through the ISO list; this covers the adjective forms for the common nationalities.
 */
const DEMONYMS: Record<string, string> = {
  سعودي: 'SAU',
  saudi: 'SAU',
  مصري: 'EGY',
  egyptian: 'EGY',
  هندي: 'IND',
  indian: 'IND',
  باكستاني: 'PAK',
  pakistani: 'PAK',
  بنغلاديشي: 'BGD',
  bangladeshi: 'BGD',
  فلبيني: 'PHL',
  filipino: 'PHL',
  يمني: 'YEM',
  yemeni: 'YEM',
  سوداني: 'SDN',
  sudanese: 'SDN',
  أردني: 'JOR',
  اردني: 'JOR',
  jordanian: 'JOR',
  سوري: 'SYR',
  syrian: 'SYR',
  نيبالي: 'NPL',
  nepali: 'NPL',
  nepalese: 'NPL',
  سريلانكي: 'LKA',
  'sri lankan': 'LKA',
  إندونيسي: 'IDN',
  اندونيسي: 'IDN',
  indonesian: 'IDN',
  لبناني: 'LBN',
  lebanese: 'LBN',
  فلسطيني: 'PSE',
  palestinian: 'PSE',
  مغربي: 'MAR',
  moroccan: 'MAR',
  تونسي: 'TUN',
  tunisian: 'TUN',
  إماراتي: 'ARE',
  emirati: 'ARE',
  كويتي: 'KWT',
  kuwaiti: 'KWT',
  بحريني: 'BHR',
  bahraini: 'BHR',
  قطري: 'QAT',
  qatari: 'QAT',
  عماني: 'OMN',
  omani: 'OMN',
  أمريكي: 'USA',
  american: 'USA',
  بريطاني: 'GBR',
  british: 'GBR',
};

/** Lower-case, trimmed, Arabic feminine ending (ة) and hamza forms folded, so "سعودية" = "سعودي". */
function fold(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/\s+/g, ' ')
    .replace(/[أإآ]/g, 'ا')
    .replace(/ة$/u, '');
}

const DEMONYM_INDEX = new Map(Object.entries(DEMONYMS).map(([key, code]) => [fold(key), code]));

/** Free text from a file (code, country name or demonym, Arabic or English) → alpha-3, or null when unknown. */
export function matchNationality(raw: string): string | null {
  const value = raw.trim();
  if (!value) return null;
  const upper = value.toUpperCase();
  if (/^[A-Z]{3}$/.test(upper) && isNationalityCode(upper)) return upper;
  if (/^[A-Z]{2}$/.test(upper) && countries.isValid(upper)) return countries.alpha2ToAlpha3(upper) ?? null;
  const demonym = DEMONYM_INDEX.get(fold(value));
  if (demonym) return demonym;
  for (const locale of ['ar', 'en'] as const) {
    const code = countries.getAlpha3Code(value, locale);
    if (code) return code;
  }
  return null;
}
