import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { type Calendar, dateError, toRecordedDate } from '@/modules/people/documentForm';
import { IQAMA_PATTERN, MOBILE_PATTERN, NAME_MAX, NATIONAL_ID_PATTERN, ibanError, isMaskedNumber, normalizeIban } from '@/modules/people/employeeForm';
import {
  type HomeCountryValues,
  NATIONAL_ADDRESS_FIELDS,
  type NationalAddressValues,
  homeCountryValues,
  isEmail,
  nationalAddressValues,
  toHomeCountry,
  toNationalAddress,
  validateHomeCountry,
  validateNationalAddress,
} from '@/modules/people/file/fileForms';
import { normalizedEmail } from '@/modules/roles/users/usersModel';
import type {
  PrehireData,
  PrehireForm,
  PrehireFormField,
  PrehireFormInput,
  PrehirePaper,
  PrehireSection,
  PrehireStatusResponse,
} from './prehireApi';

/**
 * The rules of the pre-hire screens (T-0264 S1), mirroring the server (`people::prehire`): the field catalogue, what the
 * person typed ↔ `PrehireData`, the checks said before saving, and the server's refusals as i18n keys (`people:` ns).
 */

/** The parts of the file, in form order (contract `PrehireSection`). */
export const PREHIRE_SECTIONS: readonly PrehireSection[] = ['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS', 'DEPENDANTS', 'EDUCATION', 'PAPERS'];

export type FieldCode = keyof PrehireData & string;

/** Every field a new hire can be asked for, in the order of the form (backend `prehire::form::CATALOGUE`). */
export const CATALOGUE: ReadonlyArray<{ code: FieldCode; section: PrehireSection }> = [
  ...(['first_name_ar', 'second_name_ar', 'third_name_ar', 'family_name_ar', 'first_name_en', 'second_name_en', 'third_name_en', 'family_name_en'] as const).map(
    (code) => ({ code, section: 'PERSONAL' as const }),
  ),
  ...(['nationality', 'gender', 'birth_date', 'national_id', 'iqama_number', 'passport_number', 'mobile', 'personal_email'] as const).map((code) => ({
    code,
    section: 'PERSONAL' as const,
  })),
  { code: 'national_address', section: 'ADDRESS' },
  { code: 'home_country_address', section: 'ADDRESS' },
  { code: 'iban', section: 'BANK' },
  { code: 'emergency_contacts', section: 'EMERGENCY_CONTACTS' },
  { code: 'dependants', section: 'DEPENDANTS' },
  { code: 'qualifications', section: 'EDUCATION' },
];

/** Most papers on the company's list (backend `prehire::form::MAX_PAPERS`). */
export const MAX_PAPERS = 30;
export const PAPER_NAME_MAX = 200;
/** Most entries per list in a submission (backend `prehire::data`). */
export const LIST_MAX = { emergency_contacts: 5, dependants: 20, qualifications: 20 } as const;
export type ListCode = keyof typeof LIST_MAX;
export const LIST_CODES: readonly ListCode[] = ['emergency_contacts', 'dependants', 'qualifications'];

/** The names of the PERSONAL part (the `names` step of the new hire's form, T-0264 S3). */
export const NAME_CODES = ['first_name_ar', 'second_name_ar', 'third_name_ar', 'family_name_ar', 'first_name_en', 'second_name_en', 'third_name_en', 'family_name_en'] as const;
/** One typed value each (the birth date, the addresses and the lists have their own shape). */
export const TEXT_CODES = [...NAME_CODES, 'nationality', 'gender', 'national_id', 'iqama_number', 'passport_number', 'mobile', 'personal_email', 'iban'] as const;
export type TextCode = (typeof TEXT_CODES)[number];
/** Latin-script values: typed and shown left-to-right. */
export const LTR_CODES: ReadonlySet<string> = new Set([
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'national_id',
  'iqama_number',
  'passport_number',
  'mobile',
  'personal_email',
  'iban',
]);

const PASSPORT_PATTERN = /^[0-9A-Z]{5,20}$/;
const compact = (value: string) => toLatinDigits(value).replace(/\s+/g, '').toUpperCase();

// ---- HR: where a draft's invitation stands -------------------------------------------------------

/**
 * What HR sees on a draft. NOT_SENT: never sent · WAITING: the link is out, nobody used it · LINK_ENDED: the link
 * expired or stopped before he joined (send a new one) · FILLING: he joined and fills · SUBMITTED: he sent his file ·
 * HIRED: the draft was finished · CLOSED: cancelled (or the draft discarded), his access has ended.
 */
export type Progress = 'NOT_SENT' | 'WAITING' | 'LINK_ENDED' | 'FILLING' | 'SUBMITTED' | 'HIRED' | 'CLOSED';

export function progressOf({ space, invite }: PrehireStatusResponse): Progress {
  if (!space) return 'NOT_SENT';
  if (space.status !== 'OPEN') return space.status;
  if (space.joined) return 'FILLING';
  return invite?.state === 'PENDING' ? 'WAITING' : 'LINK_ENDED';
}

/** The actions the server takes in each state (409 otherwise). */
export function actionsOf(progress: Progress): { invite: boolean; change: boolean; resend: boolean; cancel: boolean } {
  const beforeJoining = progress === 'WAITING' || progress === 'LINK_ENDED';
  return {
    invite: progress === 'NOT_SENT' || progress === 'CLOSED',
    change: beforeJoining,
    resend: beforeJoining,
    cancel: beforeJoining || progress === 'FILLING' || progress === 'SUBMITTED',
  };
}

export interface InviteValues {
  email: string;
  sections: readonly PrehireSection[];
}

/** A first invitation asks for everything but the papers when the company has none on its list. */
export function inviteValues(status: PrehireStatusResponse | null, form: PrehireForm | null): InviteValues {
  const asked = status?.space && status.space.status === 'OPEN' ? status.space.sections : null;
  const offered = offeredSections(form);
  return { email: status?.invite?.email ?? '', sections: asked ?? offered };
}

/** The sections the company's form has something in (a section without a field or paper asks for nothing). */
export function offeredSections(form: PrehireForm | null): PrehireSection[] {
  if (!form) return PREHIRE_SECTIONS.filter((section) => section !== 'PAPERS');
  return PREHIRE_SECTIONS.filter((section) =>
    section === 'PAPERS' ? form.papers.length > 0 : form.fields.some((field) => field.section === section),
  );
}

export function validateInvite(values: InviteValues): Partial<Record<'email' | 'sections', string>> {
  const errors: Partial<Record<'email' | 'sections', string>> = {};
  if (!values.email.trim()) errors.email = 'people:form.error.required';
  else if (!normalizedEmail(values.email)) errors.email = 'people:prehire.invite.error.email';
  if (values.sections.length === 0) errors.sections = 'people:prehire.invite.error.sections';
  return errors;
}

/** One sentence per refusal of invite / resend / cancel (under `people:prehire.refusal.`), or null. */
export function inviteRefusal(failure: ApiFailure): string | null {
  const has = (field: string, code: string) => failure.details.some((detail) => detail.field === field && detail.code === code);
  if (has('email', 'INVITE_OPEN')) return 'INVITE_OPEN';
  if (has('email', 'INVALID_EMAIL')) return 'INVALID_EMAIL';
  if (has('space', 'ALREADY_JOINED')) return 'ALREADY_JOINED';
  if (has('state', 'INVITE_ACCEPTED')) return 'INVITE_ACCEPTED';
  if (has('sections', 'REQUIRED')) return 'SECTIONS';
  if (failure.code === 'SERVICE_UNAVAILABLE') return 'IDENTITY_UNAVAILABLE';
  if (failure.kind === 'denied') return 'FORBIDDEN';
  if (failure.code === 'NOT_FOUND') return 'NOT_FOUND';
  return null;
}

// ---- HR: the company's form ----------------------------------------------------------------------

export interface FormRow {
  code: FieldCode;
  section: PrehireSection;
  asked: boolean;
  required: boolean;
}
export interface PaperRow {
  /** Only for React keys: papers have no id on the company's list. */
  key: string;
  name_ar: string;
  name_en: string;
  required: boolean;
}

let paperKeys = 0;
export const newPaper = (paper: Partial<Omit<PaperRow, 'key'>> = {}): PaperRow => ({
  key: `paper-${++paperKeys}`,
  name_ar: paper.name_ar ?? '',
  name_en: paper.name_en ?? '',
  required: paper.required ?? false,
});

/** Every catalogue field, asked or not, in catalogue order. */
export function formRows(form: PrehireForm): FormRow[] {
  return CATALOGUE.map(({ code, section }) => {
    const field = form.fields.find((one) => one.code === code);
    return { code, section, asked: Boolean(field), required: field?.required ?? false };
  });
}

export const paperRows = (form: PrehireForm): PaperRow[] => form.papers.map((paper) => newPaper(paper));

export interface FormErrors {
  fields?: string;
  papers: Record<string, Partial<Record<'name_ar' | 'name_en', string>>>;
  count?: string;
}

export function validateForm(rows: readonly FormRow[], papers: readonly PaperRow[]): FormErrors {
  const errors: FormErrors = { papers: {} };
  if (!rows.some((row) => row.asked)) errors.fields = 'people:prehire.form.error.noField';
  if (papers.length > MAX_PAPERS) errors.count = 'people:prehire.form.error.tooManyPapers';
  for (const paper of papers) {
    const problem: Partial<Record<'name_ar' | 'name_en', string>> = {};
    for (const name of ['name_ar', 'name_en'] as const) {
      const value = paper[name].trim();
      if (!value) problem[name] = 'people:form.error.required';
      else if (value.length > PAPER_NAME_MAX) problem[name] = 'people:form.error.too_long';
    }
    if (Object.keys(problem).length > 0) errors.papers[paper.key] = problem;
  }
  return errors;
}

export const hasFormErrors = (errors: FormErrors) => Boolean(errors.fields || errors.count || Object.keys(errors.papers).length > 0);

export function toFormInput(rows: readonly FormRow[], papers: readonly PaperRow[]): PrehireFormInput {
  return {
    fields: rows.filter((row) => row.asked).map((row) => ({ code: row.code, required: row.required })),
    papers: papers.map((paper) => ({ name_ar: paper.name_ar.trim(), name_en: paper.name_en.trim(), required: paper.required })),
  };
}

/** `papers[2].name_ar` → that paper's field; `fields[i].code` (a catalogue the screen does not know) → the field list. */
export function formServerErrors(details: ApiFailure['details'], papers: readonly PaperRow[]): FormErrors {
  const errors: FormErrors = { papers: {} };
  for (const { field, code } of details) {
    const paper = /^papers\[(\d+)\]\.(name_ar|name_en)$/.exec(field);
    if (paper) {
      const row = papers[Number(paper[1])];
      if (!row) continue;
      const problem = { ...errors.papers[row.key] };
      problem[paper[2] as 'name_ar' | 'name_en'] = code === 'TOO_LONG' ? 'people:form.error.too_long' : 'people:form.error.required';
      errors.papers[row.key] = problem;
    } else if (field === 'papers') errors.count = 'people:prehire.form.error.tooManyPapers';
    else if (field.startsWith('fields')) errors.fields = code === 'REQUIRED' ? 'people:prehire.form.error.noField' : 'people:prehire.form.error.unknownField';
  }
  return errors;
}

// ---- The person: what he types -----------------------------------------------------------------

export interface SpaceValues {
  text: Record<TextCode, string>;
  /** `stored`: the date as it was read, until it is typed anew. */
  birth: { value: string; calendar: Calendar; stored?: PrehireData['birth_date'] };
  national_address: NationalAddressValues;
  home_country_address: HomeCountryValues;
  emergency_contacts: NonNullable<PrehireData['emergency_contacts']>;
  dependants: NonNullable<PrehireData['dependants']>;
  qualifications: NonNullable<PrehireData['qualifications']>;
}

export function spaceValues(data: PrehireData): SpaceValues {
  const birth = data.birth_date ?? null;
  const hijri = birth?.calendar_source === 'HIJRI';
  return {
    text: Object.fromEntries(TEXT_CODES.map((code) => [code, data[code] ?? ''])) as Record<TextCode, string>,
    birth: { value: (hijri ? birth?.hijri : birth?.gregorian) ?? '', calendar: hijri ? 'HIJRI' : 'GREGORIAN', ...(birth ? { stored: birth } : {}) },
    national_address: nationalAddressValues(data.national_address ?? null),
    home_country_address: homeCountryValues(data.home_country_address ?? null),
    emergency_contacts: data.emergency_contacts ?? [],
    dependants: data.dependants ?? [],
    qualifications: data.qualifications ?? [],
  };
}

function textValue(code: TextCode, raw: string): string | null {
  const value = raw.trim();
  if (!value) return null;
  switch (code) {
    case 'national_id':
    case 'iqama_number':
      return toLatinDigits(value);
    case 'passport_number':
    case 'mobile':
      return compact(value);
    case 'iban':
      return normalizeIban(value);
    case 'personal_email':
      return value.toLowerCase();
    default:
      return value;
  }
}

/** The submission: only the fields of his form (another one filled = 400 NOT_ON_FORM); an empty value is null. */
export function toPrehireData(values: SpaceValues, codes: readonly string[]): PrehireData {
  const data: Record<string, unknown> = {};
  for (const code of codes) {
    if ((TEXT_CODES as readonly string[]).includes(code)) data[code] = textValue(code as TextCode, values.text[code as TextCode]);
    else if (code === 'birth_date') data[code] = values.birth.stored ?? toRecordedDate(values.birth.value, values.birth.calendar);
    else if (code === 'national_address') data[code] = toNationalAddress(values.national_address);
    else if (code === 'home_country_address') data[code] = toHomeCountry(values.home_country_address);
    else if ((LIST_CODES as readonly string[]).includes(code)) {
      const items = values[code as ListCode];
      data[code] = items.length > 0 ? items : null;
    }
  }
  return data as PrehireData;
}

/** Field path → i18n key: a text code, `birth_date`, `national_address.city`, a list code, `papers.<id>`. */
export type SpaceErrors = Record<string, string>;

/** The checks the server makes on a save, said before it (`prehire::data::validate`). */
export function validateSpace(values: SpaceValues, codes: readonly string[], today: string): SpaceErrors {
  const errors: SpaceErrors = {};
  const asked = new Set(codes);
  const text = (code: TextCode) => (asked.has(code) ? values.text[code].trim() : '');
  for (const code of NAME_CODES) if (text(code).length > NAME_MAX) errors[code] = 'people:form.error.too_long';
  const id = toLatinDigits(text('national_id'));
  // HR's review shows the numbers masked (T-0116 q818-1): the mask sent back unchanged keeps the value.
  if (id && !isMaskedNumber(id) && !NATIONAL_ID_PATTERN.test(id)) errors.national_id = /^[0-9]{10}$/.test(id) ? 'people:form.error.national_id_prefix' : 'people:form.error.id_length';
  const iqama = toLatinDigits(text('iqama_number'));
  if (iqama && !isMaskedNumber(iqama) && !IQAMA_PATTERN.test(iqama)) errors.iqama_number = /^[0-9]{10}$/.test(iqama) ? 'people:form.error.iqama_prefix' : 'people:form.error.id_length';
  const passport = compact(text('passport_number'));
  if (passport && !isMaskedNumber(passport) && !PASSPORT_PATTERN.test(passport)) errors.passport_number = 'people:form.error.passport';
  const mobile = compact(text('mobile'));
  if (mobile && !MOBILE_PATTERN.test(mobile)) errors.mobile = 'people:form.error.mobile';
  const email = text('personal_email');
  if (email && !isEmail(email)) errors.personal_email = 'people:file.error.email';
  const iban = text('iban');
  const ibanProblem = iban ? ibanError(iban) : null;
  if (ibanProblem) errors.iban = `people:form.error.${ibanProblem}`;
  if (asked.has('birth_date')) {
    const problem = dateError(values.birth.value, values.birth.calendar);
    const date = problem ? null : toRecordedDate(values.birth.value, values.birth.calendar);
    if (problem) errors.birth_date = problem;
    else if (date && date.gregorian >= today) errors.birth_date = 'people:form.error.birth_future';
  }
  if (asked.has('national_address')) {
    for (const [field, key] of Object.entries(validateNationalAddress(values.national_address))) errors[`national_address.${field}`] = key!;
  }
  if (asked.has('home_country_address')) {
    for (const [field, key] of Object.entries(validateHomeCountry(values.home_country_address))) errors[`home_country_address.${field}`] = key!;
  }
  return errors;
}

/** The code a field path belongs to (`national_address.city` → `national_address`, `dependants[1].name` → `dependants`). */
export const codeOfPath = (path: string) => path.split(/[.[]/)[0]!;

/** True when the field has a value he typed (the required check and the step states use it). */
export function filled(values: SpaceValues, code: string): boolean {
  if ((TEXT_CODES as readonly string[]).includes(code)) return values.text[code as TextCode].trim() !== '';
  if (code === 'birth_date') return values.birth.value.trim() !== '';
  if (code === 'national_address') return toNationalAddress(values.national_address) !== null;
  if (code === 'home_country_address') return toHomeCountry(values.home_country_address) !== null;
  if ((LIST_CODES as readonly string[]).includes(code)) return values[code as ListCode].length > 0;
  return false;
}

/** A paper counts when one of its files passed the check (one still being checked does not, yet). */
export function paperProblem(paper: PrehirePaper): 'REQUIRED' | 'BEING_CHECKED' | null {
  if (!paper.required) return null;
  const checked = paper.files.usable - paper.files.being_checked;
  if (checked > 0) return null;
  return paper.files.being_checked > 0 ? 'BEING_CHECKED' : 'REQUIRED';
}

/** What he must still give before he may send: required fields and papers (the server decides again). */
export function missingForSubmit(values: SpaceValues, fields: readonly PrehireFormField[], papers: readonly PrehirePaper[]): SpaceErrors {
  const errors: SpaceErrors = {};
  for (const field of fields) if (field.required && !filled(values, field.code)) errors[field.code] = 'people:form.error.required';
  for (const paper of papers) {
    const problem = paperProblem(paper);
    if (problem) errors[`papers.${paper.id}`] = problem === 'REQUIRED' ? 'people:prehire.space.paper.required' : 'people:prehire.space.paper.beingChecked';
  }
  return errors;
}

const SERVER_KEY: Readonly<Record<string, string>> = {
  REQUIRED: 'people:form.error.required',
  IN_FUTURE: 'people:form.error.birth_future',
  TOO_LONG: 'people:form.error.too_long',
  TOO_MANY: 'people:prehire.space.error.tooMany',
};

/** A save or send refused with 400: each detail on its field; one in a list entry on the list. */
export function spaceServerErrors(details: ApiFailure['details']): SpaceErrors {
  const errors: SpaceErrors = {};
  for (const { field, code } of details) {
    if (field.startsWith('papers.')) {
      errors[field] = code === 'BEING_CHECKED' ? 'people:prehire.space.paper.beingChecked' : 'people:prehire.space.paper.required';
    } else if (/^(emergency_contacts|dependants|qualifications)\[/.test(field)) {
      errors[codeOfPath(field)] = 'people:prehire.space.error.entry';
    } else if (field === 'birth_date.gregorian') {
      errors.birth_date = SERVER_KEY[code] ?? 'people:form.error.invalid';
    } else if (field.startsWith('national_address.') || field.startsWith('home_country_address.')) {
      errors[field] = SERVER_KEY[code] ?? 'people:form.error.invalid';
    } else {
      errors[field] = code === 'NOT_ON_FORM' ? 'people:prehire.space.error.notOnForm' : (SERVER_KEY[code] ?? 'people:form.error.invalid');
    }
  }
  return errors;
}

/** A 409 of the person's own calls: what happened meanwhile. */
export type SpaceConflict = 'CHANGED' | 'SUBMITTED' | 'NOT_ACCEPTED' | 'NOTICE_CHANGED';

export function spaceConflict(failure: ApiFailure): SpaceConflict | null {
  const has = (field: string, code: string) => failure.details.some((detail) => detail.field === field && detail.code === code);
  if (has('version', 'CHANGED')) return 'CHANGED';
  if (has('version', 'NOTICE_CHANGED')) return 'NOTICE_CHANGED';
  if (has('space', 'SUBMITTED')) return 'SUBMITTED';
  if (has('privacy', 'NOT_ACCEPTED')) return 'NOT_ACCEPTED';
  return null;
}

/** The asked fields of one section, in form order. */
export const fieldsOf = (fields: readonly PrehireFormField[], section: PrehireSection) => fields.filter((field) => field.section === section);

export { NATIONAL_ADDRESS_FIELDS };
