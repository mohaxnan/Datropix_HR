import { http, HttpResponse, type RequestHandler } from 'msw';
import { CATALOGUE, MAX_PAPERS, PAPER_NAME_MAX } from '@/modules/prehire/prehireModel';
import { DRAFT_CODES, REASON_MAX } from '@/modules/prehire/reviewModel';
import {
  HIRE_PAPER_OWNER_TYPE,
  type InviteView,
  PAPER_OWNER_TYPE,
  type PrehireData,
  type PrehireForm,
  type PrehireFormInput,
  type PrehirePaper,
  type PrehirePaperType,
  type PrehireReview,
  type PrehireSection,
  type PrehireSignIn,
  type PrehireSpace,
} from '@/modules/prehire/prehireApi';
import { errorBody } from './employeeFileHandlers';
import type { FilesDb } from './filesHandlers';

/** HR's review of a sent file (S2): kept beside the submission, never shown to him. */
export interface MockReview {
  accepted: PrehireSection[];
  edited: PrehireSection[];
  /** HR's values of the edited sections. */
  edits: PrehireData;
}

export interface MockSpace {
  space: PrehireSpace;
  data: PrehireData;
  inviteIds: string[];
  review: MockReview;
  returned: { reason: string; returned_at: string } | null;
}

/** What publishing needs of the people mock: the draft, finishing it with the accepted values, the employees. */
export interface PrehireHire {
  draft: (draftId: string) => { version: number; data: Record<string, unknown> } | null;
  /** Finishes the draft with `values` (only the accepted ones) and writes the rest to the new employee. */
  publish: (draftId: string, values: PrehireData) => Response | { id: string };
  employeeKnown: (employeeId: string) => boolean;
}

/**
 * The pre-hire space (T-0264 S1: `people::prehire`, `routes/prehire.rs`; S2: `prehire::review`) with the server's
 * rules and refusals in its order. The person's session is `db.me` (the space he joined); `joinSpace` is what
 * accepting the invitation does. Synthetic data only.
 */
export interface PrehireDb {
  form: PrehireForm;
  spaces: MockSpace[];
  invites: InviteView[];
  /** The space of the signed-in new hire; null = not a pre-hire session (404 on his routes). */
  me: string | null;
  /** Addresses with another open invitation of the company (409 `email` INVITE_OPEN). */
  otherOpen: Set<string>;
  /** The identity service does not answer (503 on invite / resend). */
  identityDown: boolean;
  /** Drafts that exist (404 otherwise). */
  draftIds: () => readonly string[];
  files: FilesDb | null;
  /** Today in Saudi time (birth date in the future). */
  today: string;
  seq: number;
  /** Set by the people mock (S2 publish); null = publishing answers 404. */
  hire: PrehireHire | null;
  /** The papers each employee brought, by employee id (`listEmployeeHirePapers`). */
  hirePapers: Map<string, PrehirePaper[]>;
  /** Every publish, as the audit event names it (tests read it). */
  published: Array<{ space: string; employee: string; sections: PrehireSection[]; left_out: PrehireSection[]; sign_in: PrehireSignIn; files: number }>;
}

/** The notice version the server shows (backend `prehire::PRIVACY_NOTICE_VERSION`). */
export const MOCK_NOTICE_VERSION = 'prehire-2026-12-26';
const DEFAULT_REQUIRED = ['first_name_ar', 'family_name_ar', 'first_name_en', 'family_name_en', 'nationality', 'gender', 'birth_date'];
const MS_48_HOURS = 48 * 3_600_000;
const ME_MEMBERSHIP = '44444444-4444-4444-8444-444444444444';

export function builtInForm(): PrehireForm {
  return {
    fields: CATALOGUE.map(({ code, section }) => ({ code, section, required: DEFAULT_REQUIRED.includes(code) })),
    papers: [],
    built_in: true,
  };
}

export function createPrehireDb(overrides: Partial<PrehireDb> = {}): PrehireDb {
  return {
    form: builtInForm(),
    spaces: [],
    invites: [],
    me: null,
    otherOpen: new Set(),
    identityDown: false,
    draftIds: () => [],
    files: null,
    today: '2026-12-26',
    seq: 0,
    hire: null,
    hirePapers: new Map(),
    published: [],
    ...overrides,
  };
}

const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const now = () => new Date().toISOString();
const isLive = (space: PrehireSpace) => space.status === 'OPEN' || space.status === 'SUBMITTED';
const asciiEmail = (raw: string) => {
  const email = raw.trim().toLowerCase();
  return /^[\x21-\x7e]+@[\x21-\x7e]+\.[\x21-\x7e]+$/.test(email) && email.length <= 254 ? email : null;
};

function refuse(status: number, code: string, field: string, reason: string) {
  return errorBody(status, code, [{ field, code: reason }]);
}

/** The paper counts as the files module has them now. */
function present(db: PrehireDb, space: PrehireSpace): PrehireSpace {
  const files = db.files?.files ?? [];
  const papers = space.papers.map((paper) => {
    const states = files.filter(({ record }) => record.owner_type === PAPER_OWNER_TYPE && record.owner_id === paper.id).map(({ record }) => record.status);
    const count = (...which: string[]) => states.filter((state) => which.includes(state)).length;
    return { ...paper, files: { usable: count('CLEAN', 'QUARANTINED'), being_checked: count('QUARANTINED'), refused: count('INFECTED', 'SCAN_FAILED') } };
  });
  return { ...space, papers };
}

function liveOf(db: PrehireDb, draftId: string) {
  return db.spaces.find(({ space }) => space.draft_id === draftId && isLive(space)) ?? null;
}

function newestOf(db: PrehireDb, draftId: string) {
  return [...db.spaces].reverse().find(({ space }) => space.draft_id === draftId) ?? null;
}

function inviteOf(db: PrehireDb, entry: { inviteIds: string[] } | null): InviteView | null {
  const id = entry?.inviteIds.at(-1);
  return db.invites.find((invite) => invite.id === id) ?? null;
}

function sendInvite(db: PrehireDb, entry: { inviteIds: string[] }, email: string): InviteView {
  for (const id of entry.inviteIds) {
    const open = db.invites.find((invite) => invite.id === id && invite.state === 'PENDING');
    if (open) Object.assign(open, { state: 'REVOKED', revoked_at: now() });
  }
  const created = new Date();
  const invite: InviteView = {
    id: uuid('0a640000', ++db.seq),
    kind: 'PREHIRE',
    email,
    role_codes: [],
    state: 'PENDING',
    created_at: created.toISOString(),
    expires_at: new Date(created.getTime() + MS_48_HOURS).toISOString(),
    accepted_at: null,
    revoked_at: null,
    invited_by_membership_id: ME_MEMBERSHIP,
  };
  db.invites.push(invite);
  entry.inviteIds.push(invite.id);
  return invite;
}

/** The fields and papers of the chosen sections, copied from the company's form at the time of the invitation. */
function copyForm(db: PrehireDb, sections: readonly PrehireSection[]) {
  const ordered = (['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS', 'DEPENDANTS', 'EDUCATION', 'PAPERS'] as const).filter((one) => sections.includes(one));
  return {
    sections: ordered,
    fields: db.form.fields.filter((field) => ordered.includes(field.section)),
    papers: ordered.includes('PAPERS')
      ? db.form.papers.map((paper) => ({ id: uuid('0a650000', ++db.seq), ...paper, files: { usable: 0, being_checked: 0, refused: 0 } }))
      : [],
  };
}

/** A space as `invitePrehire` opens it (tests and the demo). */
export function openSpace(db: PrehireDb, draftId: string, email: string, sections: readonly PrehireSection[]) {
  const created = now();
  const entry: MockSpace = {
    space: {
      id: uuid('0a660000', ++db.seq),
      draft_id: draftId,
      employee_id: null,
      status: 'OPEN',
      ...copyForm(db, sections),
      joined: false,
      privacy_notice_version: MOCK_NOTICE_VERSION,
      privacy_accepted_version: null,
      privacy_accepted_at: null,
      submitted_at: null,
      returned_at: null,
      published_at: null,
      version: 0,
      created_at: created,
      updated_at: created,
    },
    data: {},
    inviteIds: [],
    review: { accepted: [], edited: [], edits: {} },
    returned: null,
  };
  db.spaces.push(entry);
  sendInvite(db, entry, email);
  return entry;
}

/** What accepting the invitation does: he joins, and his session is this space. */
export function joinSpace(db: PrehireDb, spaceId: string): void {
  const entry = db.spaces.find(({ space }) => space.id === spaceId);
  if (!entry) return;
  entry.space.joined = true;
  const invite = inviteOf(db, entry);
  if (invite) Object.assign(invite, { state: 'ACCEPTED', accepted_at: now() });
  db.me = spaceId;
}

/** What sending his file does (tests and the demo): the notice read, these values saved, the file sent. */
export function submitSpace(db: PrehireDb, spaceId: string, data: PrehireData): void {
  const entry = db.spaces.find(({ space }) => space.id === spaceId);
  if (!entry) return;
  const at = now();
  entry.data = data;
  Object.assign(entry.space, {
    privacy_accepted_version: MOCK_NOTICE_VERSION,
    privacy_accepted_at: at,
    status: 'SUBMITTED',
    submitted_at: at,
    version: entry.space.version + 2,
    updated_at: at,
  });
}

function validForm(input: PrehireFormInput): Array<{ field: string; code: string }> {
  const problems: Array<{ field: string; code: string }> = [];
  if (input.fields.length === 0) problems.push({ field: 'fields', code: 'REQUIRED' });
  const seen = new Set<string>();
  input.fields.forEach((field, index) => {
    if (!CATALOGUE.some(({ code }) => code === field.code)) problems.push({ field: `fields[${index}].code`, code: 'UNKNOWN' });
    else if (seen.has(field.code)) problems.push({ field: `fields[${index}].code`, code: 'DUPLICATE' });
    seen.add(field.code);
  });
  if (input.papers.length > MAX_PAPERS) problems.push({ field: 'papers', code: 'TOO_MANY' });
  input.papers.forEach((paper: PrehirePaperType, index) => {
    for (const name of ['name_ar', 'name_en'] as const) {
      const value = paper[name].trim();
      if (!value) problems.push({ field: `papers[${index}].${name}`, code: 'REQUIRED' });
      else if (value.length > PAPER_NAME_MAX) problems.push({ field: `papers[${index}].${name}`, code: 'TOO_LONG' });
    }
  });
  return problems;
}

const filled = (value: unknown) => value !== null && value !== undefined && !(typeof value === 'string' && value.trim() === '') && !(Array.isArray(value) && value.length === 0);

/** The person's change rules (`own::may_change`), in the server's order. */
function mayChange(entry: { space: PrehireSpace }, version: number) {
  if (entry.space.status !== 'OPEN') return refuse(409, 'CONFLICT', 'space', 'SUBMITTED');
  if (entry.space.privacy_accepted_version !== MOCK_NOTICE_VERSION) return refuse(409, 'CONFLICT', 'privacy', 'NOT_ACCEPTED');
  if (entry.space.version !== version) return refuse(409, 'CONFLICT', 'version', 'CHANGED');
  return null;
}

function checkData(db: PrehireDb, data: PrehireData, codes: readonly string[]): Array<{ field: string; code: string }> {
  const offForm = Object.entries(data)
    .filter(([code, value]) => filled(value) && !codes.includes(code))
    .map(([code]) => ({ field: code, code: 'NOT_ON_FORM' }));
  if (offForm.length > 0) return offForm;
  const problems: Array<{ field: string; code: string }> = [];
  if (data.national_id && !/^1[0-9]{9}$/.test(data.national_id)) problems.push({ field: 'national_id', code: 'INVALID_FORMAT' });
  if (data.iqama_number && !/^2[0-9]{9}$/.test(data.iqama_number)) problems.push({ field: 'iqama_number', code: 'INVALID_FORMAT' });
  if (data.iban && !/^SA[0-9]{22}$/.test(data.iban)) problems.push({ field: 'iban', code: 'INVALID_FORMAT' });
  if (data.birth_date && data.birth_date.gregorian >= db.today) problems.push({ field: 'birth_date', code: 'IN_FUTURE' });
  if ((data.emergency_contacts?.length ?? 0) > 5) problems.push({ field: 'emergency_contacts', code: 'TOO_MANY' });
  data.emergency_contacts?.forEach((contact, index) => {
    if (!/^\+?[0-9]{8,15}$/.test(contact.phone)) problems.push({ field: `emergency_contacts[${index}].phone`, code: 'INVALID_FORMAT' });
  });
  return problems;
}

const sectionOf = (code: string) => CATALOGUE.find((one) => one.code === code)?.section ?? null;
const codesIn = (space: PrehireSpace, sections: readonly PrehireSection[]) =>
  space.fields.filter((field) => sections.includes(field.section)).map((field) => field.code);
const pick = (data: PrehireData, codes: readonly string[]) =>
  Object.fromEntries(codes.map((code) => [code, (data as Record<string, unknown>)[code] ?? null]).filter(([, value]) => filled(value))) as PrehireData;
const sameValue = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** His values with HR's values of the edited sections (`review::reviewed_of`). */
function reviewedOf(entry: MockSpace): PrehireData {
  const codes = codesIn(entry.space, entry.review.edited);
  const kept = Object.fromEntries(Object.entries(entry.data).filter(([code]) => !codes.includes(code)));
  return { ...kept, ...pick(entry.review.edits, codes) } as PrehireData;
}

function reviewOf(db: PrehireDb, entry: MockSpace): PrehireReview {
  const draft = db.hire?.draft(entry.space.draft_id ?? '') ?? { version: 0, data: {} };
  const reviewed = reviewedOf(entry);
  const form = entry.space.fields.map((field) => field.code);
  return {
    space: present(db, entry.space),
    draft_version: draft.version,
    submitted: entry.data,
    reviewed,
    draft: pick(draft.data as PrehireData, form.filter((code) => DRAFT_CODES.has(code))),
    sections: entry.space.sections.map((section) => ({
      section,
      accepted: entry.review.accepted.includes(section),
      edited: entry.review.edited.includes(section),
      changed_fields: codesIn(entry.space, [section]).filter(
        (code) => !sameValue((entry.data as Record<string, unknown>)[code], (reviewed as Record<string, unknown>)[code]),
      ),
    })),
  };
}

export function createPrehireHandlers(db: PrehireDb): RequestHandler[] {
  if (db.files) {
    // The person may add or remove while OPEN and after the notice; HR only opens (`papers::PrehirePapers`).
    db.files.modules[PAPER_OWNER_TYPE] = (ownerId, action) => {
      const entry = db.spaces.find(({ space }) => space.papers.some((paper) => paper.id === ownerId));
      if (!entry || !isLive(entry.space)) return { status: 404 };
      if (action === 'open' || action === 'check') return null;
      if (db.me !== entry.space.id) return { status: 403 };
      if (entry.space.status !== 'OPEN') return { status: 409, field: 'space', code: 'SUBMITTED' };
      if (entry.space.privacy_accepted_version !== MOCK_NOTICE_VERSION) return { status: 409, field: 'privacy', code: 'NOT_ACCEPTED' };
      return null;
    };
    // On the employee file: opened and removed by HR, nothing is added (`papers::EmployeeHirePapers`).
    db.files.modules[HIRE_PAPER_OWNER_TYPE] = (ownerId, action) => {
      const known = [...db.hirePapers.values()].some((papers) => papers.some((paper) => paper.id === ownerId));
      if (!known) return { status: 404 };
      return action === 'attach' ? { status: 403 } : null;
    };
  }
  const draftKnown = (id: string) => db.draftIds().includes(id);
  const mine = () => db.spaces.find(({ space }) => space.id === db.me && isLive(space)) ?? null;
  // The reason only while the file is with him again (`own::returned`).
  const own = (entry: MockSpace) =>
    HttpResponse.json({ space: present(db, entry.space), data: entry.data, returned: entry.space.status === 'OPEN' ? entry.returned : null });
  /** The draft's live space while it is SUBMITTED, at `version` when given (`review::sent`). */
  const sent = (draftId: string, version?: number): MockSpace | Response => {
    const live = liveOf(db, draftId);
    if (!live) return errorBody(404, 'NOT_FOUND');
    if (live.space.status !== 'SUBMITTED') return refuse(409, 'CONFLICT', 'space', 'NOT_SUBMITTED');
    if (version !== undefined && version !== live.space.version) return refuse(409, 'CONFLICT', 'version', 'CHANGED');
    return live;
  };
  const bump = (entry: MockSpace) => Object.assign(entry.space, { version: entry.space.version + 1, updated_at: now() });
  const answer = (entry: { space: PrehireSpace; inviteIds: string[] }, status = 200) =>
    HttpResponse.json({ space: present(db, entry.space), invite: inviteOf(db, entry) }, { status });

  return [
    http.get('*/v1/people/prehire-form', () => HttpResponse.json(db.form)),
    http.put('*/v1/people/prehire-form', async ({ request }) => {
      const input = (await request.json()) as PrehireFormInput;
      const problems = validForm(input);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      const order = CATALOGUE.map(({ code }) => code as string);
      db.form = {
        fields: [...input.fields]
          .sort((a, b) => order.indexOf(a.code) - order.indexOf(b.code))
          .map((field) => ({ ...field, section: CATALOGUE.find(({ code }) => code === field.code)!.section })),
        papers: input.papers.map((paper) => ({ name_ar: paper.name_ar.trim(), name_en: paper.name_en.trim(), required: paper.required })),
        built_in: false,
      };
      return HttpResponse.json(db.form);
    }),

    http.get('*/v1/people/employee-drafts/:id/prehire', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const entry = liveOf(db, id) ?? newestOf(db, id);
      return HttpResponse.json({ space: entry ? present(db, entry.space) : null, invite: inviteOf(db, entry) });
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/invite', async ({ params, request }) => {
      const id = String(params.id);
      const input = (await request.json()) as { email: string; sections: PrehireSection[] };
      if (input.sections.length === 0) return refuse(400, 'VALIDATION_FAILED', 'sections', 'REQUIRED');
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      if (live?.space.joined) return refuse(409, 'CONFLICT', 'space', 'ALREADY_JOINED');
      const email = asciiEmail(input.email);
      if (!email) return refuse(400, 'VALIDATION_FAILED', 'email', 'INVALID_EMAIL');
      if (db.otherOpen.has(email)) return refuse(409, 'CONFLICT', 'email', 'INVITE_OPEN');
      if (db.identityDown) return errorBody(503, 'SERVICE_UNAVAILABLE');
      if (live) {
        Object.assign(live.space, copyForm(db, input.sections), { updated_at: now() });
        sendInvite(db, live, email);
        return answer(live, 201);
      }
      return answer(openSpace(db, id, email, input.sections), 201);
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/resend', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      const last = inviteOf(db, live);
      if (!live || !last) return errorBody(404, 'NOT_FOUND');
      if (last.state === 'ACCEPTED') return refuse(409, 'CONFLICT', 'state', 'INVITE_ACCEPTED');
      if (db.identityDown) return errorBody(503, 'SERVICE_UNAVAILABLE');
      sendInvite(db, live, last.email);
      return answer(live, 201);
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/cancel', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      if (!live) return errorBody(404, 'NOT_FOUND');
      for (const inviteId of live.inviteIds) {
        const open = db.invites.find((invite) => invite.id === inviteId && invite.state === 'PENDING');
        if (open) Object.assign(open, { state: 'REVOKED', revoked_at: now() });
      }
      Object.assign(live.space, { status: 'CLOSED', updated_at: now() });
      if (db.me === live.space.id) db.me = null;
      return answer(live);
    }),

    // b264-2: a draft whose new hire joined is finished by publishing his file; otherwise the drafts mock finishes it.
    http.post('*/v1/people/employee-drafts/:id/finish', ({ params }) => {
      const live = liveOf(db, String(params.id));
      return live?.space.joined ? refuse(409, 'CONFLICT', 'space', 'JOINED') : undefined;
    }),
    http.get('*/v1/people/employee-drafts/:id/prehire/review', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const entry = sent(id);
      return entry instanceof Response ? entry : HttpResponse.json(reviewOf(db, entry));
    }),
    http.put('*/v1/people/employee-drafts/:id/prehire/review/:section', async ({ params, request }) => {
      const id = String(params.id);
      const section = String(params.section) as PrehireSection;
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const input = (await request.json()) as { version: number; accepted: boolean; data?: PrehireData | null };
      const entry = sent(id, input.version);
      if (entry instanceof Response) return entry;
      if (!entry.space.sections.includes(section)) return refuse(400, 'VALIDATION_FAILED', 'section', 'NOT_ASKED');
      const codes = codesIn(entry.space, [section]);
      const review = entry.review;
      if (input.data && section === 'PAPERS') return refuse(400, 'VALIDATION_FAILED', 'data', 'NOT_EDITABLE');
      if (input.data) {
        const problems = checkData(db, input.data, codes);
        if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
        const others = Object.fromEntries(Object.entries(review.edits).filter(([code]) => !codes.includes(code)));
        review.edits = { ...others, ...pick(input.data, codes) } as PrehireData;
        if (!review.edited.includes(section)) review.edited.push(section);
      } else {
        review.edits = Object.fromEntries(Object.entries(review.edits).filter(([code]) => !codes.includes(code))) as PrehireData;
        review.edited = review.edited.filter((one) => one !== section);
      }
      review.accepted = input.accepted ? [...new Set([...review.accepted, section])] : review.accepted.filter((one) => one !== section);
      bump(entry);
      return HttpResponse.json(reviewOf(db, entry));
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/return', async ({ params, request }) => {
      const id = String(params.id);
      const input = (await request.json()) as { version: number; reason: string };
      const reason = input.reason.trim();
      if (!reason) return refuse(400, 'VALIDATION_FAILED', 'reason', 'REQUIRED');
      if ([...reason].length > REASON_MAX) return refuse(400, 'VALIDATION_FAILED', 'reason', 'TOO_LONG');
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const entry = sent(id, input.version);
      if (entry instanceof Response) return entry;
      const at = now();
      entry.review = { accepted: [], edited: [], edits: {} };
      entry.returned = { reason, returned_at: at };
      Object.assign(entry.space, { status: 'OPEN', returned_at: at });
      bump(entry);
      return HttpResponse.json(present(db, entry.space));
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/publish', async ({ params, request }) => {
      const id = String(params.id);
      const input = (await request.json()) as { version: number; draft_version: number; sign_in: PrehireSignIn };
      const draft = db.hire?.draft(id);
      if (!db.hire || !draft) return errorBody(404, 'NOT_FOUND');
      if (draft.version !== input.draft_version) return refuse(409, 'CONFLICT', 'version', 'DRAFT_CHANGED');
      const entry = sent(id, input.version);
      if (entry instanceof Response) return entry;
      const accepted = entry.space.sections.filter((section) => entry.review.accepted.includes(section));
      const written = entry.space.fields.filter((field) => accepted.includes(sectionOf(field.code)!)).map((field) => field.code);
      const made = db.hire.publish(id, pick(reviewedOf(entry), written));
      if (made instanceof Response) return made;
      let files = 0;
      if (accepted.includes('PAPERS')) {
        for (const paper of entry.space.papers) {
          for (const { record } of db.files?.files ?? []) {
            if (record.owner_type !== PAPER_OWNER_TYPE || record.owner_id !== paper.id) continue;
            record.owner_type = HIRE_PAPER_OWNER_TYPE;
            files += 1;
          }
        }
        db.hirePapers.set(made.id, entry.space.papers);
      }
      const at = now();
      Object.assign(entry.space, { status: 'HIRED', employee_id: made.id, draft_id: null, published_at: at, updated_at: at });
      // LINK makes the sign-in his employee user, DROP ends it: either way the pre-hire session is over.
      if (db.me === entry.space.id) db.me = null;
      db.published.push({
        space: entry.space.id,
        employee: made.id,
        sections: accepted,
        left_out: entry.space.sections.filter((section) => !accepted.includes(section)),
        sign_in: input.sign_in,
        files,
      });
      return HttpResponse.json(made, { status: 201 });
    }),
    http.get('*/v1/people/employees/:id/hire-papers', ({ params }) => {
      const id = String(params.id);
      if (db.hire && !db.hire.employeeKnown(id)) return errorBody(404, 'NOT_FOUND');
      const files = db.files?.files ?? [];
      const items = (db.hirePapers.get(id) ?? []).map((paper) => {
        const states = files.filter(({ record }) => record.owner_type === HIRE_PAPER_OWNER_TYPE && record.owner_id === paper.id).map(({ record }) => record.status);
        const count = (...which: string[]) => states.filter((state) => which.includes(state)).length;
        return { ...paper, files: { usable: count('CLEAN', 'QUARANTINED'), being_checked: count('QUARANTINED'), refused: count('INFECTED', 'SCAN_FAILED') } };
      });
      return HttpResponse.json({ items });
    }),

    http.get('*/v1/prehire/me', () => {
      const entry = mine();
      return entry ? own(entry) : errorBody(404, 'NOT_FOUND');
    }),
    http.post('*/v1/prehire/me/privacy', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version } = (await request.json()) as { version: string };
      if (version !== MOCK_NOTICE_VERSION) return refuse(409, 'CONFLICT', 'version', 'NOTICE_CHANGED');
      Object.assign(entry.space, { privacy_accepted_version: version, privacy_accepted_at: now() });
      return own(entry);
    }),
    http.put('*/v1/prehire/me/submission', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version, data } = (await request.json()) as { version: number; data: PrehireData };
      const no = mayChange(entry, version);
      if (no) return no;
      const problems = checkData(db, data, entry.space.fields.map(({ code }) => code));
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      entry.data = Object.fromEntries(Object.entries(data).filter(([, value]) => filled(value)));
      Object.assign(entry.space, { version: entry.space.version + 1, updated_at: now() });
      return own(entry);
    }),
    http.post('*/v1/prehire/me/submit', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version } = (await request.json()) as { version: number };
      const no = mayChange(entry, version);
      if (no) return no;
      const data = entry.data as Record<string, unknown>;
      const problems = [
        ...entry.space.fields.filter((field) => field.required && !filled(data[field.code])).map((field) => ({ field: field.code, code: 'REQUIRED' })),
        ...present(db, entry.space).papers.flatMap((paper) => {
          if (!paper.required || paper.files.usable - paper.files.being_checked > 0) return [];
          return [{ field: `papers.${paper.id}`, code: paper.files.being_checked > 0 ? 'BEING_CHECKED' : 'REQUIRED' }];
        }),
      ];
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      Object.assign(entry.space, { status: 'SUBMITTED', submitted_at: now(), updated_at: now() });
      return own(entry);
    }),
  ];
}
