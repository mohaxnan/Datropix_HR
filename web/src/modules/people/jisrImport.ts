import { addDays, hijriToCivilDate, isCivilDate, isExistingHijriDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { type FormErrors, type FormValues, emptyValues, toInput, validate } from './employeeForm';
import { matchNationality } from './nationalities';
import type { EmployeeInput, OrgUnit, Position } from './peopleTypes';

/**
 * "Import from Jisr Excel" — turns the rows of an employee export (.xlsx, read in the browser) into
 * `EmployeeInput` bodies. Pure functions: no file or network access here (see `readWorkbook.ts`).
 *
 * The exact column titles of a Jisr export are not pinned (no verified sample in this repo), so columns
 * are matched by common Arabic/English HR header words and the user can change every mapping on screen.
 */

export const IMPORT_FIELDS = [
  'employee_code',
  'full_name_ar',
  'full_name_en',
  'first_name_ar',
  'second_name_ar',
  'third_name_ar',
  'family_name_ar',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'gender',
  'birth_date',
  'nationality',
  'mobile',
  'id_number',
  'passport_number',
  'iban',
  'hire_date',
  'org_unit',
  'position',
] as const;

export type ImportField = (typeof IMPORT_FIELDS)[number];
/** Import field → column index in the sheet (null = not in the file). */
export type ColumnMapping = Record<ImportField, number | null>;

/** At most this many data rows per file (a bigger company imports in parts). */
export const MAX_IMPORT_ROWS = 1000;
export const MAX_IMPORT_BYTES = 5 * 1024 * 1024;

/** Header words per field (compared after `foldHeader`). Our own list of common HR column titles. */
const HEADER_ALIASES: Record<ImportField, readonly string[]> = {
  employee_code: ['employee number', 'employee no', 'employee no.', 'employee id', 'employee code', 'emp no', 'emp id', 'رقم الموظف', 'الرقم الوظيفي', 'كود الموظف'],
  full_name_ar: ['الاسم', 'اسم الموظف', 'الاسم بالعربي', 'الاسم بالعربية', 'الاسم الكامل', 'الاسم العربي', 'arabic name', 'name (arabic)', 'name ar', 'full name (arabic)'],
  full_name_en: ['english name', 'name (english)', 'name en', 'full name', 'full name (english)', 'employee name', 'name', 'الاسم بالانجليزي', 'الاسم بالانجليزية', 'الاسم الانجليزي'],
  first_name_ar: ['الاسم الاول', 'الاسم الأول بالعربي', 'first name (arabic)'],
  second_name_ar: ['اسم الاب', 'father name (arabic)'],
  third_name_ar: ['اسم الجد', 'grandfather name (arabic)'],
  family_name_ar: ['اسم العائلة', 'العائلة', 'family name (arabic)'],
  first_name_en: ['first name', 'first name (english)'],
  second_name_en: ['father name', 'middle name', 'second name'],
  third_name_en: ['grandfather name', 'third name'],
  family_name_en: ['family name', 'last name', 'surname', 'family name (english)'],
  gender: ['gender', 'sex', 'الجنس', 'النوع'],
  birth_date: ['date of birth', 'birth date', 'birthdate', 'dob', 'تاريخ الميلاد'],
  nationality: ['nationality', 'country', 'الجنسية'],
  mobile: ['mobile', 'mobile number', 'phone', 'phone number', 'رقم الجوال', 'الجوال', 'رقم الهاتف', 'الهاتف'],
  id_number: ['id number', 'national id', 'iqama number', 'iqama', 'id', 'id/iqama', 'رقم الهوية', 'رقم الاقامة', 'رقم الهوية/الاقامة', 'الهوية', 'الاقامة', 'رقم الهوية / الاقامة'],
  passport_number: ['passport number', 'passport', 'passport no', 'رقم الجواز', 'رقم جواز السفر', 'الجواز'],
  iban: ['iban', 'iban number', 'bank iban', 'رقم الايبان', 'الايبان', 'ايبان', 'رقم الحساب البنكي'],
  hire_date: ['joining date', 'hire date', 'date of joining', 'start date', 'join date', 'تاريخ التعيين', 'تاريخ الالتحاق', 'تاريخ المباشرة', 'تاريخ الانضمام'],
  org_unit: ['department', 'القسم', 'الادارة', 'الإدارة'],
  position: ['job title', 'position', 'title', 'المسمى الوظيفي', 'الوظيفة', 'المسمى'],
};

/** Lower-case, spaces collapsed, Arabic hamza forms and tatweel folded, `:`/`*` dropped. */
export function foldHeader(value: unknown): string {
  return String(value ?? '')
    .trim()
    .toLowerCase()
    .replace(/[:*]/g, '')
    .replace(/ـ/g, '')
    .replace(/[أإآ]/g, 'ا')
    .replace(/\s+/g, ' ')
    .trim();
}

const ALIAS_INDEX: ReadonlyMap<string, ImportField> = new Map(
  IMPORT_FIELDS.flatMap((field) => HEADER_ALIASES[field].map((alias) => [foldHeader(alias), field] as const)),
);

export function emptyMapping(): ColumnMapping {
  return Object.fromEntries(IMPORT_FIELDS.map((field) => [field, null])) as ColumnMapping;
}

/** Header row → mapping by known header words (first column wins when two match the same field). */
export function autoMap(headers: readonly unknown[]): ColumnMapping {
  const mapping = emptyMapping();
  headers.forEach((header, index) => {
    const field = ALIAS_INDEX.get(foldHeader(header));
    if (field && mapping[field] === null) mapping[field] = index;
  });
  return mapping;
}

/** Index of the header row: the first of the first 10 rows with ≥ 3 known header words (else the first non-empty row). */
export function findHeaderRow(rows: readonly (readonly unknown[])[]): number {
  for (let i = 0; i < Math.min(rows.length, 10); i += 1) {
    const known = (rows[i] ?? []).filter((cell) => ALIAS_INDEX.has(foldHeader(cell))).length;
    if (known >= 3) return i;
  }
  const first = rows.findIndex((row) => row.some((cell) => String(cell ?? '').trim() !== ''));
  return first === -1 ? 0 : first;
}

/** A cell as trimmed text with Latin digits (numbers without exponent or thousands separators). */
export function cellText(cell: unknown): string {
  if (cell === null || cell === undefined) return '';
  if (typeof cell === 'number') return Number.isInteger(cell) ? cell.toFixed(0) : String(cell);
  return toLatinDigits(String(cell)).trim();
}

/** Excel serial day (1900 date system) → civil date; `45000` → `2023-03-15`. */
export function excelSerialToCivilDate(serial: number): string {
  return addDays('1899-12-30', Math.floor(serial));
}

export interface ParsedDate {
  gregorian: string;
  /** The Hijri value exactly as written, when the cell held a Hijri date. */
  hijri: string | null;
}

/**
 * A date cell → civil date. Accepts an Excel date (serial number), `YYYY-MM-DD`, `YYYY/MM/DD`,
 * `DD/MM/YYYY` and `DD-MM-YYYY`; a year 1300–1600 is read as Umm al-Qura Hijri. Null when unreadable.
 */
export function parseDateCell(cell: unknown): ParsedDate | null {
  if (typeof cell === 'number' && Number.isFinite(cell) && cell > 0) {
    return { gregorian: excelSerialToCivilDate(cell), hijri: null };
  }
  const text = cellText(cell).replace(/\s*(هـ|ه|AH|م)$/i, '');
  if (!text) return null;
  let match = /^([0-9]{4})[-/.]([0-9]{1,2})[-/.]([0-9]{1,2})$/.exec(text);
  let parts: [string, string, string] | null = match ? [match[1]!, match[2]!, match[3]!] : null;
  if (!parts) {
    match = /^([0-9]{1,2})[-/.]([0-9]{1,2})[-/.]([0-9]{4})$/.exec(text);
    if (match) parts = [match[3]!, match[2]!, match[1]!];
  }
  if (!parts) return null;
  const iso = `${parts[0]}-${parts[1].padStart(2, '0')}-${parts[2].padStart(2, '0')}`;
  const year = Number(parts[0]);
  if (year >= 1300 && year <= 1600) {
    return isExistingHijriDate(iso) ? { gregorian: hijriToCivilDate(iso), hijri: iso } : null;
  }
  return isCivilDate(iso) ? { gregorian: iso, hijri: null } : null;
}

const MALE = new Set(['ذكر', 'male', 'm', 'رجل']);
const FEMALE = new Set(['انثى', 'أنثى', 'female', 'f', 'امراة', 'امرأة']);

export function parseGender(cell: unknown): 'MALE' | 'FEMALE' | null {
  const value = cellText(cell).toLowerCase();
  if (MALE.has(value)) return 'MALE';
  if (FEMALE.has(value)) return 'FEMALE';
  return null;
}

/** Saudi mobile written as a number loses its leading 0 (`501234567` → `0501234567`). */
export function parseMobile(cell: unknown): string {
  const value = cellText(cell).replace(/[\s-]/g, '');
  return /^5[0-9]{8}$/.test(value) ? `0${value}` : value;
}

const NAME_JOINERS = new Set(['عبد', 'abd', 'abdul', 'abdel', 'bin', 'بن', 'ابو', 'أبو', 'abu', 'al', 'el']);

/**
 * A full name → first / father / grandfather / family. Joiner words stay with the next word
 * ("عبد الله" is one name). More than four parts: the middle ones go to the grandfather's name.
 */
export function splitFullName(full: string): [string, string, string, string] {
  const words = full.trim().split(/\s+/).filter(Boolean);
  const parts: string[] = [];
  for (let i = 0; i < words.length; i += 1) {
    const word = words[i]!;
    if (NAME_JOINERS.has(word.toLowerCase()) && i + 1 < words.length) {
      parts.push(`${word} ${words[i + 1]}`);
      i += 1;
    } else parts.push(word);
  }
  if (parts.length === 0) return ['', '', '', ''];
  if (parts.length === 1) return [parts[0]!, '', '', ''];
  const first = parts[0]!;
  const family = parts[parts.length - 1]!;
  const middle = parts.slice(1, -1);
  return [first, middle[0] ?? '', middle.slice(1).join(' '), family];
}

export interface ImportContext {
  legalEntityId: string;
  units: readonly OrgUnit[];
  positions: readonly Position[];
  today: string;
}

export interface ImportRow {
  /** Row number as the user sees it in Excel (1-based, header included). */
  line: number;
  values: FormValues;
  /** Problems by form field (i18n keys); a row with errors is not sent. */
  errors: FormErrors;
  /** Cells that were in the file but could not be used (kept empty): i18n keys. */
  warnings: string[];
  input: EmployeeInput | null;
}

function matchByName<T>(raw: string, items: readonly T[], names: (item: T) => [string, string]): T | null {
  const wanted = foldHeader(raw);
  if (!wanted) return null;
  return items.find((item) => names(item).some((name) => foldHeader(name) === wanted)) ?? null;
}

/** Data rows (after the header) → checked import rows. Empty rows are skipped; duplicates in the file are errors. */
export function buildImportRows(
  rows: readonly (readonly unknown[])[],
  headerIndex: number,
  mapping: ColumnMapping,
  context: ImportContext,
): ImportRow[] {
  const result: ImportRow[] = [];
  const seenCodes = new Set<string>();
  const seenIds = new Set<string>();
  for (let r = headerIndex + 1; r < rows.length; r += 1) {
    const row = rows[r] ?? [];
    if (!row.some((cell) => cellText(cell) !== '')) continue;
    const cell = (field: ImportField): unknown => (mapping[field] === null ? '' : row[mapping[field]!]);
    const text = (field: ImportField) => cellText(cell(field));
    const values = emptyValues();
    const warnings: string[] = [];

    values.employee_code = text('employee_code');
    const [firstAr, secondAr, thirdAr, familyAr] = splitFullName(text('full_name_ar'));
    const [firstEn, secondEn, thirdEn, familyEn] = splitFullName(text('full_name_en'));
    values.first_name_ar = text('first_name_ar') || firstAr;
    values.second_name_ar = text('second_name_ar') || secondAr;
    values.third_name_ar = text('third_name_ar') || thirdAr;
    values.family_name_ar = text('family_name_ar') || familyAr;
    values.first_name_en = text('first_name_en') || firstEn;
    values.second_name_en = text('second_name_en') || secondEn;
    values.third_name_en = text('third_name_en') || thirdEn;
    values.family_name_en = text('family_name_en') || familyEn;

    const genderText = text('gender');
    values.gender = parseGender(genderText) ?? '';
    if (genderText && !values.gender) warnings.push('people:import.warn.gender');

    const birthText = text('birth_date');
    const birth = parseDateCell(cell('birth_date'));
    values.birth_date = birth?.gregorian ?? '';
    if (birthText && !birth) warnings.push('people:import.warn.birthDate');

    const nationalityText = text('nationality');
    const nationality = matchNationality(nationalityText);
    values.nationality = nationality ?? (nationalityText ? nationalityText : 'SAU');
    values.mobile = parseMobile(cell('mobile'));

    values.id_number = text('id_number').replace(/\s+/g, '');
    values.id_type = values.id_number.startsWith('2') ? 'IQAMA' : 'NATIONAL_ID';
    values.passport_number = text('passport_number');
    values.iban = text('iban');

    const hire = parseDateCell(cell('hire_date'));
    values.hire_date = hire?.gregorian ?? text('hire_date');
    values.legal_entity_id = context.legalEntityId;

    const unitText = text('org_unit');
    const unit = matchByName(unitText, context.units, (u) => [u.name_ar, u.name_en]);
    values.org_unit_id = unit?.id ?? '';
    if (unitText && !unit) warnings.push('people:import.warn.orgUnit');
    const positionText = text('position');
    const position = matchByName(positionText, context.positions, (p) => [p.title_ar, p.title_en]);
    values.position_id = position?.id ?? '';
    if (positionText && !position) warnings.push('people:import.warn.position');

    const errors = validate(values, { today: context.today });
    if (values.employee_code && seenCodes.has(values.employee_code)) errors.employee_code = 'people:import.error.duplicateInFile';
    if (values.id_number && seenIds.has(values.id_number)) errors.id_number = 'people:import.error.duplicateInFile';
    if (values.employee_code) seenCodes.add(values.employee_code);
    if (values.id_number) seenIds.add(values.id_number);

    const ok = Object.keys(errors).length === 0;
    const input = ok ? toInput(values) : null;
    // A Hijri birth date from the file is kept as written (CONSTRAINTS §6).
    if (input && birth?.hijri) input.birth_date = { gregorian: birth.gregorian, hijri: birth.hijri, calendar_source: 'HIJRI' };
    result.push({ line: r + 1, values, errors, warnings, input });
    if (result.length >= MAX_IMPORT_ROWS) break;
  }
  return result;
}
