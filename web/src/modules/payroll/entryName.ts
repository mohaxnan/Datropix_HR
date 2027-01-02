import type { EntryName } from './payrollTypes';

/** The longest name of an addition or a deduction (contract `RunEntryInput.name_ar`). */
export const MAX_ENTRY_NAME = 60;

/** Marks above or below a letter and the tatweel, then characters nobody sees. */
const DIACRITICS = /[\u0300-\u036F]|[\u0610-\u061A]|\u0640|[\u064B-\u065F]|\u0670|[\u06D6-\u06DC]|[\u06DF-\u06E4]|\u06E7|\u06E8|[\u06EA-\u06ED]/g;
const INVISIBLE = /[\u00AD\u061C\u200B-\u200F\u202A-\u202E\u2060-\u2069\uFEFF]/g;
const LETTERS: Record<string, string> = { ٱ: 'ا', ة: 'ه', ى: 'ي', ی: 'ي', ک: 'ك' };

/**
 * The name without spelling differences (spaces, letter case, diacritics, Arabic letter forms and
 * digits), as the server compares names (backend `entry_names.rs` `match_key`). Here it only finds
 * the offered name that was typed in full; the server decides again when a name is sent.
 */
export function nameKey(name: string): string {
  return name
    .normalize('NFKD')
    .replace(INVISIBLE, '')
    .replace(DIACRITICS, '')
    .toLowerCase()
    .replace(/[ٱةىیک]/g, (letter) => LETTERS[letter] ?? letter)
    .replace(/[٠-٩]/g, (digit) => String(digit.charCodeAt(0) - 0x0660))
    .replace(/[۰-۹]/g, (digit) => String(digit.charCodeAt(0) - 0x06f0))
    .replace(/\s+/g, ' ')
    .trim();
}

/** As {@link nameKey}, and with or without the Arabic article: so the server compares allowances (`components.rs` `allowance_key`). */
export const allowanceKey = (name: string) => nameKey(name).split(' ').map((word) => (word.startsWith('ال') && word.length >= 5 ? word.slice(2) : word)).join(' ');

/** Without punctuation, the Arabic article and the word "deduction": so the server compares a name with those of the calculation (`entry_names.rs` `plain_words`). */
export const plainWords = (name: string): string =>
  nameKey(name)
    .split(/[^\p{L}\p{N}]+/u)
    .map((word) => (word.startsWith('ال') && word.length >= 5 ? word.slice(2) : word))
    .filter((word) => !['', 'حسم', 'خصم', 'deduction'].includes(word))
    .join(' ');

/** What the system takes or pays by itself and an entry may do by hand as well, by the code of its line (`names.twice.<code>`). */
export type TakenLine = 'ABSENCE' | 'GOSI_EMPLOYEE' | 'DISCIPLINARY_DEDUCTION' | 'ADD_READY_BUSINESS_TRIP' | 'ADD_READY_FLIGHT_TICKET';
const TAKEN_LINES: readonly string[] = ['ABSENCE', 'GOSI_EMPLOYEE', 'DISCIPLINARY_DEDUCTION', 'ADD_READY_BUSINESS_TRIP', 'ADD_READY_FLIGHT_TICKET'] satisfies TakenLine[];
/** What the server says of it (`also_taken_by_system`); a line this page has no words for is not named. */
export const takenLine = (code: string | null | undefined): TakenLine | null => (code && TAKEN_LINES.includes(code) ? (code as TakenLine) : null);

const TAKEN_ALREADY = {
  ABSENCE: ['غياب', 'absence', 'absent'],
  GOSI_EMPLOYEE: ['تأمينات', 'تأمينات اجتماعية', 'التأمينات الاجتماعية (حصة الموظف)', 'gosi', 'gosi (employee share)', 'insurance', 'social insurance'],
} as const;

/** A deduction may be named so, but the calculation takes this by itself: the employee could be charged twice. */
export function takenAlready(...names: readonly string[]): TakenLine | null {
  const typed = names.map(plainWords);
  return (['ABSENCE', 'GOSI_EMPLOYEE'] as const).find((what) => TAKEN_ALREADY[what].some((name) => typed.includes(plainWords(name)))) ?? null;
}

/** The i18n key of what is wrong with a typed name, or null. Reserved names are the server's to refuse. */
export function nameProblem(name: string, most = MAX_ENTRY_NAME): string | null {
  const text = name.trim().replace(/\s+/g, ' ');
  if (!text) return 'form.required';
  if ([...text].length > most) return most === MAX_ENTRY_NAME ? 'entries.error.nameLong' : 'form.tooLong';
  return /[\p{L}\p{N}]/u.test(text) ? null : 'entries.error.nameSymbols';
}

/** The offered name the typed text already is: by its own name first, then by its English name. */
export function sameName(items: readonly EntryName[], typed: string): EntryName | null {
  const key = nameKey(typed);
  if (!key) return null;
  return items.find((item) => nameKey(item.name_ar) === key) ?? items.find((item) => nameKey(item.name_en ?? '') === key) ?? null;
}

/** The letters typed so far are part of the name, in Arabic or English. */
export function nameContains(item: Pick<EntryName, 'name_ar' | 'name_en'>, key: string): boolean {
  return nameKey(item.name_ar).includes(key) || nameKey(item.name_en ?? '').includes(key);
}
