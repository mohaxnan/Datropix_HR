import type { LetterInput, LetterLanguage, LetterTemplate, LetterType } from './lettersTypes';

/** Server limits (T-0123 `letters.rs` / `templates.rs`). */
export const ADDRESSEE_MAX = 200;
export const PURPOSE_MAX = 500;
export const TITLE_MAX = 200;
export const BODY_MAX = 8000;

/** Types whose request names an addressee: the embassy's country, or the bank. */
export const NEEDS_ADDRESSEE: ReadonlySet<LetterType> = new Set(['EMBASSY', 'SALARY_TRANSFER']);
/** Types whose request must say why. */
export const NEEDS_PURPOSE: ReadonlySet<LetterType> = new Set(['NOC']);

export interface LetterFormValues {
  employee_id: string;
  letter_type: LetterType;
  language: LetterLanguage;
  addressee: string;
  purpose: string;
}

export type LetterFormErrors = Partial<Record<keyof LetterFormValues, string>>;

export function emptyLetterForm(language: LetterLanguage): LetterFormValues {
  return { employee_id: '', letter_type: 'SALARY_CERTIFICATE', language, addressee: '', purpose: '' };
}

/** Client check before sending (the server checks again). Error values are i18n keys. */
export function validateLetterRequest(
  values: LetterFormValues,
  { onBehalf }: { onBehalf: boolean },
): { errors: LetterFormErrors; body: LetterInput | null } {
  const errors: LetterFormErrors = {};
  const addressee = values.addressee.trim();
  const purpose = values.purpose.trim();
  if (onBehalf && !values.employee_id) errors.employee_id = 'form.required';
  if (NEEDS_ADDRESSEE.has(values.letter_type)) {
    if (!addressee) errors.addressee = 'form.required';
    else if (addressee.length > ADDRESSEE_MAX) errors.addressee = 'form.tooLong';
  }
  if (NEEDS_PURPOSE.has(values.letter_type) && !purpose) errors.purpose = 'form.required';
  else if (purpose.length > PURPOSE_MAX) errors.purpose = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  const body: LetterInput = {
    letter_type: values.letter_type,
    language: values.language,
    // An addressee only travels with the types that print one.
    addressee: NEEDS_ADDRESSEE.has(values.letter_type) ? addressee : null,
    purpose: purpose || null,
  };
  if (onBehalf) body.employee_id = values.employee_id;
  return { errors, body };
}

// --- templates ---------------------------------------------------------------------------------

/** The keys of the `{{…}}` tokens in `text`, in order — same rule as the server (`templates::tokens`). */
export function placeholderTokens(text: string): string[] {
  const out: string[] = [];
  let rest = text;
  for (;;) {
    const start = rest.indexOf('{{');
    if (start < 0) break;
    const after = rest.slice(start + 2);
    const end = after.indexOf('}}');
    if (end < 0) {
      out.push('{{');
      break;
    }
    out.push(after.slice(0, end).trim());
    rest = after.slice(end + 2);
  }
  return out;
}

/** Tokens that are not in the placeholder list (unique, in order). */
export function unknownPlaceholders(text: string, known: Iterable<string>): string[] {
  const allowed = new Set(known);
  return [...new Set(placeholderTokens(text).filter((key) => !allowed.has(key)))];
}

export interface TemplateFormValues {
  title: string;
  body: string;
  active: boolean;
}

export type TemplateFormErrors = Partial<Record<'title' | 'body', string>>;

export function validateTemplate(values: TemplateFormValues, known: readonly string[]): TemplateFormErrors {
  const errors: TemplateFormErrors = {};
  const title = values.title.trim();
  if (!title) errors.title = 'form.required';
  else if (title.length > TITLE_MAX) errors.title = 'form.tooLong';
  else if (unknownPlaceholders(title, known).length > 0) errors.title = 'templates.error.unknown';
  if (!values.body.trim()) errors.body = 'form.required';
  else if (values.body.length > BODY_MAX) errors.body = 'form.tooLong';
  else if (unknownPlaceholders(values.body, known).length > 0) errors.body = 'templates.error.unknown';
  return errors;
}

/** Inserts `{{key}}` at the caret (replacing a selection); returns the new text and caret. */
export function insertPlaceholder(text: string, key: string, start: number, end: number): { text: string; caret: number } {
  const token = `{{${key}}}`;
  const from = Math.max(0, Math.min(start, text.length));
  const to = Math.max(from, Math.min(end, text.length));
  return { text: text.slice(0, from) + token + text.slice(to), caret: from + token.length };
}

export function templateKey(template: Pick<LetterTemplate, 'letter_type' | 'language'>): string {
  return `${template.letter_type}/${template.language}`;
}

// --- public verification -------------------------------------------------------------------------

/** A typed code, cleaned for the URL and display: letters/digits only, upper case, groups of 4. */
export function tidyVerificationCode(raw: string): string {
  const plain = raw.toUpperCase().replace(/[^0-9A-Z]/g, '');
  return plain.match(/.{1,4}/g)?.join('-') ?? '';
}

/** The verification result the public page shows. */
export type VerifyOutcome = 'VALID' | 'REVOKED' | 'NOT_VALID';

export function verifyOutcome(result: { valid: boolean; letter_type?: LetterType | null }): VerifyOutcome {
  if (result.valid) return 'VALID';
  return result.letter_type ? 'REVOKED' : 'NOT_VALID';
}

// --- download ------------------------------------------------------------------------------------

/** Saves a Blob as a file through a temporary link. */
export function saveBlob(fileName: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}
