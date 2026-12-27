import type { ApiFailure } from '@/lib/apiResult';
import { type DraftErrors, draftServerErrors } from '@/modules/people/drafts/draftModel';
import type { PrehireData, PrehireFormField, PrehireReview, PrehireSection, PrehireSectionReview } from './prehireApi';
import { type SpaceErrors, fieldsOf, spaceServerErrors } from './prehireModel';

/**
 * The rules of HR's review of a sent pre-hire file (T-0264 S2), mirroring the server (`people::prehire::review`):
 * which fields are private, what publishing needs, and every refusal as one sentence key (under `people:prehire.`).
 */

/** Fields of the private part of an employee file (backend `review::PERSONAL_CODES`): reading them needs `people.personal.read`. */
export const PRIVATE_CODES: ReadonlySet<string> = new Set(['personal_email', 'national_address', 'home_country_address', 'emergency_contacts', 'dependants']);

/** Fields a draft holds (backend `review::DRAFT_CODES`): shown beside the draft's value; an empty one keeps the draft's. */
export const DRAFT_CODES: ReadonlySet<string> = new Set([
  'first_name_ar',
  'second_name_ar',
  'third_name_ar',
  'family_name_ar',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'nationality',
  'gender',
  'birth_date',
  'national_id',
  'iqama_number',
  'passport_number',
  'mobile',
  'iban',
]);

/** HR's reason for sending a file back: 1–1000 characters (backend `MAX_REASON_CHARS`, counted by code point). */
export const REASON_MAX = 1000;

export const hasPrivateFields = (fields: readonly PrehireFormField[]) => fields.some((field) => PRIVATE_CODES.has(field.code));

/** A section with a private field: HR's own values of it need `people.personal.write`. */
export const isPrivateSection = (fields: readonly PrehireFormField[], section: PrehireSection) => hasPrivateFields(fieldsOf(fields, section));

/** The codes of one section on his form, in form order. */
export const codesOf = (fields: readonly PrehireFormField[], section: PrehireSection) => fieldsOf(fields, section).map((field) => field.code);

/**
 * Publishing writes home data, emergency contacts or dependants: the server then also asks `people.personal.write`
 * (an accepted ADDRESS, EMERGENCY_CONTACTS or DEPENDANTS, or an accepted PERSONAL whose form has the personal e-mail).
 */
export function publishNeedsPersonalWrite(review: PrehireReview): boolean {
  const accepted = new Set(review.sections.filter((one) => one.accepted).map((one) => one.section));
  if (accepted.has('ADDRESS') || accepted.has('EMERGENCY_CONTACTS') || accepted.has('DEPENDANTS')) return true;
  return accepted.has('PERSONAL') && review.space.fields.some((field) => field.code === 'personal_email');
}

/** How a section stands in HR's review. */
export type SectionLook = 'OPEN' | 'ACCEPTED' | 'ACCEPTED_EDITED' | 'EDITED';

export function lookOf(section: PrehireSectionReview): SectionLook {
  if (section.accepted) return section.edited ? 'ACCEPTED_EDITED' : 'ACCEPTED';
  return section.edited ? 'EDITED' : 'OPEN';
}

/** Only the given fields of a submission (the body of a section decision). */
export function onlyCodes(data: PrehireData, codes: readonly string[]): PrehireData {
  const values = data as Record<string, unknown>;
  return Object.fromEntries(codes.map((code) => [code, values[code] ?? null])) as PrehireData;
}

const filled = (value: unknown) =>
  value !== null && value !== undefined && !(typeof value === 'string' && value.trim() === '') && !(Array.isArray(value) && value.length === 0);

/** The value of a field in a submission, or null when it is empty. */
export function valueOf(data: PrehireData, code: string): unknown {
  const value = (data as Record<string, unknown>)[code];
  return filled(value) ? value : null;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/**
 * How the value that would be published stands against the draft's: NONE (draft field, nothing in the draft yet),
 * SAME, DIFFERENT (the draft's is replaced), KEPT (nothing sent: the draft's value stays). Null = not a draft field.
 */
export type DraftCompare = 'NONE' | 'SAME' | 'DIFFERENT' | 'KEPT';

export function compareWithDraft(review: PrehireReview, code: string): DraftCompare | null {
  if (!DRAFT_CODES.has(code)) return null;
  const draft = valueOf(review.draft, code);
  const published = valueOf(review.reviewed, code);
  if (draft === null) return 'NONE';
  if (published === null) return 'KEPT';
  return same(draft, published) ? 'SAME' : 'DIFFERENT';
}

export function validateReason(reason: string): 'REQUIRED' | 'TOO_LONG' | null {
  const text = reason.trim();
  if (!text) return 'REQUIRED';
  return [...text].length > REASON_MAX ? 'TOO_LONG' : null;
}

/** Why the review could not be read (null = say the general failure). */
export type ReadProblem = 'NOT_SUBMITTED' | 'GONE' | 'PERSONAL_READ' | 'EMPLOYEE_WRITE';

/** `privateForm`: the space's form has a private field (read from `getPrehireStatus` after a 403). */
export function readProblem(failure: ApiFailure, privateForm: boolean | null): ReadProblem | null {
  if (failure.details.some((detail) => detail.field === 'space' && detail.code === 'NOT_SUBMITTED')) return 'NOT_SUBMITTED';
  if (failure.code === 'NOT_FOUND') return 'GONE';
  if (failure.kind === 'denied') return privateForm ? 'PERSONAL_READ' : 'EMPLOYEE_WRITE';
  return null;
}

/** A refusal of a decision, a send-back or a publish, as one sentence (`people:prehire.reviewRefusal.<key>`). */
export type ReviewRefusal =
  | 'CHANGED'
  | 'DRAFT_CHANGED'
  | 'NOT_SUBMITTED'
  | 'NOT_ASKED'
  | 'NOT_EDITABLE'
  | 'TOO_LONG'
  | 'PERSONAL_WRITE'
  | 'EMPLOYEE_WRITE'
  | 'GONE';

/** `personal`: the call touched private data (then a 403 is about `people.personal.write`). */
export function reviewRefusal(failure: ApiFailure, { personal }: { personal: boolean }): ReviewRefusal | null {
  const has = (field: string, code: string) => failure.details.some((detail) => detail.field === field && detail.code === code);
  if (has('version', 'CHANGED')) return 'CHANGED';
  if (has('version', 'DRAFT_CHANGED')) return 'DRAFT_CHANGED';
  if (has('space', 'NOT_SUBMITTED')) return 'NOT_SUBMITTED';
  if (has('section', 'NOT_ASKED')) return 'NOT_ASKED';
  if (has('data', 'NOT_EDITABLE')) return 'NOT_EDITABLE';
  if (has('data', 'TOO_LONG')) return 'TOO_LONG';
  if (failure.kind === 'denied') return personal ? 'PERSONAL_WRITE' : 'EMPLOYEE_WRITE';
  if (failure.code === 'NOT_FOUND') return 'GONE';
  return null;
}

/** The refusals after which the review must be read again before anything else is decided. */
export const needsReload = (refusal: ReviewRefusal | null) => refusal === 'CHANGED' || refusal === 'DRAFT_CHANGED' || refusal === 'NOT_SUBMITTED';

/** A refused section edit (400): each problem on its field of the edit form. */
export function editServerErrors(failure: ApiFailure): SpaceErrors {
  return failure.code === 'VALIDATION_FAILED' ? spaceServerErrors(failure.details.filter((detail) => detail.field !== 'data' && detail.field !== 'section')) : {};
}

/**
 * A publish refused like finishing the draft: a field is missing or wrong (400), or taken by another employee (409
 * DUPLICATE). Named on the draft's own fields (a `contract.` field included); empty = not that refusal.
 */
export function publishDraftProblems(failure: ApiFailure): DraftErrors {
  return failure.code === 'VALIDATION_FAILED' || failure.code === 'CONFLICT' ? draftServerErrors(failure.details) : {};
}
