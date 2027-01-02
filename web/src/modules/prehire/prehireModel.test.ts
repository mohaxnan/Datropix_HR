import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import type { InviteView, PrehireForm, PrehirePaper, PrehireSpace, PrehireStatusResponse } from './prehireApi';
import {
  CATALOGUE,
  actionsOf,
  formRows,
  formServerErrors,
  inviteRefusal,
  inviteValues,
  missingForSubmit,
  newPaper,
  offeredSections,
  paperProblem,
  progressOf,
  spaceConflict,
  spaceServerErrors,
  spaceValues,
  toFormInput,
  toPrehireData,
  validateForm,
  validateInvite,
  validateSpace,
} from './prehireModel';

const failure = (details: Array<{ field: string; code: string }>, code = 'CONFLICT', kind: ApiFailure['kind'] = 'error'): ApiFailure => ({
  kind,
  code,
  requestId: null,
  details,
});

const space = (over: Partial<PrehireSpace> = {}): PrehireSpace => ({
  id: 's1',
  draft_id: 'd1',
  employee_id: null,
  status: 'OPEN',
  sections: ['PERSONAL'],
  fields: [],
  papers: [],
  joined: false,
  privacy_notice_version: 'prehire-2026-12-26',
  privacy_accepted_version: null,
  privacy_accepted_at: null,
  submitted_at: null,
  version: 0,
  created_at: '2026-12-26T08:00:00Z',
  updated_at: '2026-12-26T08:00:00Z',
  ...over,
});
const invite = (state: InviteView['state']): InviteView => ({
  id: 'i1',
  kind: 'PREHIRE',
  email: 'new.hire@example.com',
  role_codes: [],
  state,
  created_at: '2026-12-26T08:00:00Z',
  expires_at: '2026-12-28T08:00:00Z',
  accepted_at: null,
  revoked_at: null,
  invited_by_membership_id: null,
});
const status = (s: PrehireSpace | null, i: InviteView | null): PrehireStatusResponse => ({ space: s, invite: i });
const paper = (files: PrehirePaper['files'], required = true): PrehirePaper => ({ id: 'p1', name_ar: 'هوية', name_en: 'ID', required, files });

describe('where a draft invitation stands (HR)', () => {
  it('reads every state from the space and its newest invitation', () => {
    expect(progressOf(status(null, null))).toBe('NOT_SENT');
    expect(progressOf(status(space(), invite('PENDING')))).toBe('WAITING');
    expect(progressOf(status(space(), invite('EXPIRED')))).toBe('LINK_ENDED');
    // The inviter lost his rights (s707-1): the link was stopped before anyone joined.
    expect(progressOf(status(space(), invite('REVOKED')))).toBe('LINK_ENDED');
    expect(progressOf(status(space({ joined: true }), invite('ACCEPTED')))).toBe('FILLING');
    expect(progressOf(status(space({ status: 'SUBMITTED', joined: true }), invite('ACCEPTED')))).toBe('SUBMITTED');
    expect(progressOf(status(space({ status: 'HIRED' }), null))).toBe('HIRED');
    expect(progressOf(status(space({ status: 'CLOSED' }), invite('REVOKED')))).toBe('CLOSED');
  });

  it('offers only what the server takes in each state', () => {
    expect(actionsOf('NOT_SENT')).toEqual({ invite: true, change: false, resend: false, cancel: false });
    expect(actionsOf('WAITING')).toEqual({ invite: false, change: true, resend: true, cancel: true });
    expect(actionsOf('LINK_ENDED')).toEqual({ invite: false, change: true, resend: true, cancel: true });
    // Joined: resend answers 409 INVITE_ACCEPTED and changing the parts 409 ALREADY_JOINED.
    expect(actionsOf('FILLING')).toEqual({ invite: false, change: false, resend: false, cancel: true });
    expect(actionsOf('SUBMITTED')).toEqual({ invite: false, change: false, resend: false, cancel: true });
    expect(actionsOf('HIRED')).toEqual({ invite: false, change: false, resend: false, cancel: false });
    expect(actionsOf('CLOSED')).toEqual({ invite: true, change: false, resend: false, cancel: false });
  });

  it('starts the dialog with the parts the company form can fill, or the parts already asked', () => {
    const form: PrehireForm = { fields: CATALOGUE.filter(({ section }) => section !== 'BANK').map(({ code, section }) => ({ code, section, required: false })), papers: [], built_in: false };
    expect(offeredSections(form)).toEqual(['PERSONAL', 'ADDRESS', 'EMERGENCY_CONTACTS', 'DEPENDANTS', 'EDUCATION']);
    expect(offeredSections({ ...form, papers: [{ name_ar: 'هوية', name_en: 'ID', required: true }] })).toContain('PAPERS');
    expect(inviteValues(status(null, null), form)).toEqual({ email: '', sections: offeredSections(form) });
    expect(inviteValues(status(space({ sections: ['BANK'] }), invite('PENDING')), form)).toEqual({ email: 'new.hire@example.com', sections: ['BANK'] });
  });

  it('checks the address and the parts before sending, and names each refusal', () => {
    expect(validateInvite({ email: '', sections: [] })).toEqual({ email: 'people:form.error.required', sections: 'people:prehire.invite.error.sections' });
    expect(validateInvite({ email: 'سارة@example.com', sections: ['PERSONAL'] })).toEqual({ email: 'people:prehire.invite.error.email' });
    expect(validateInvite({ email: ' New.Hire@Example.com ', sections: ['PERSONAL'] })).toEqual({});
    expect(inviteRefusal(failure([{ field: 'email', code: 'INVITE_OPEN' }]))).toBe('INVITE_OPEN');
    expect(inviteRefusal(failure([{ field: 'space', code: 'ALREADY_JOINED' }]))).toBe('ALREADY_JOINED');
    expect(inviteRefusal(failure([{ field: 'state', code: 'INVITE_ACCEPTED' }]))).toBe('INVITE_ACCEPTED');
    expect(inviteRefusal(failure([], 'SERVICE_UNAVAILABLE'))).toBe('IDENTITY_UNAVAILABLE');
    expect(inviteRefusal(failure([], 'FORBIDDEN', 'denied'))).toBe('FORBIDDEN');
    expect(inviteRefusal(failure([], 'NOT_FOUND'))).toBe('NOT_FOUND');
    expect(inviteRefusal(failure([], 'INTERNAL'))).toBeNull();
  });
});

describe('the company form', () => {
  const form: PrehireForm = {
    fields: [
      { code: 'first_name_ar', section: 'PERSONAL', required: true },
      { code: 'iban', section: 'BANK', required: false },
    ],
    papers: [{ name_ar: 'هوية', name_en: 'ID', required: true }],
    built_in: false,
  };

  it('lists every catalogue field and sends only the asked ones; a required field is asked', () => {
    const rows = formRows(form);
    expect(rows).toHaveLength(22);
    expect(rows.find((row) => row.code === 'first_name_ar')).toMatchObject({ asked: true, required: true });
    expect(rows.find((row) => row.code === 'mobile')).toMatchObject({ asked: false, required: false });
    const papers = [newPaper({ name_ar: ' شهادة ', name_en: 'Certificate', required: false })];
    expect(toFormInput(rows, papers)).toEqual({
      fields: [
        { code: 'first_name_ar', required: true },
        { code: 'iban', required: false },
      ],
      papers: [{ name_ar: 'شهادة', name_en: 'Certificate', required: false }],
    });
  });

  it('refuses a form without fields and a paper without both names, before and after the server', () => {
    const none = formRows(form).map((row) => ({ ...row, asked: false, required: false }));
    const blank = newPaper({ name_ar: 'هوية' });
    const errors = validateForm(none, [blank]);
    expect(errors.fields).toBe('people:prehire.form.error.noField');
    expect(errors.papers[blank.key]).toEqual({ name_en: 'people:form.error.required' });
    const server = formServerErrors(
      [
        { field: 'papers[0].name_ar', code: 'TOO_LONG' },
        { field: 'fields[3].code', code: 'UNKNOWN' },
      ],
      [blank],
    );
    expect(server.papers[blank.key]).toEqual({ name_ar: 'people:form.error.too_long' });
    expect(server.fields).toBe('people:prehire.form.error.unknownField');
  });
});

describe('what the new hire types', () => {
  const codes = ['first_name_ar', 'national_id', 'mobile', 'iban', 'birth_date', 'national_address', 'emergency_contacts'];

  it('sends only the fields of his form, empty ones as null, values the way the server stores them', () => {
    const values = spaceValues({});
    values.text.first_name_ar = ' ريم ';
    values.text.national_id = '١٠٠٠٠٠٧٠٠١';
    values.text.mobile = '050 123 4567';
    values.text.iban = 'sa03 8000 0000 6080 1016 7519';
    values.text.passport_number = 'A1234567';
    values.birth = { value: '1999-04-01', calendar: 'GREGORIAN' };
    values.national_address.short_address = 'riya2929';
    expect(toPrehireData(values, codes)).toEqual({
      first_name_ar: 'ريم',
      national_id: '1000007001',
      mobile: '0501234567',
      iban: 'SA0380000000608010167519',
      birth_date: { gregorian: '1999-04-01', hijri: null, calendar_source: 'GREGORIAN' },
      national_address: expect.objectContaining({ short_address: 'RIYA2929', street: null }),
      emergency_contacts: null,
    });
  });

  it('keeps a Hijri birth date as written', () => {
    const values = spaceValues({ birth_date: { gregorian: '1999-12-31', hijri: '1420-09-23', calendar_source: 'HIJRI' } });
    expect(values.birth).toMatchObject({ value: '1420-09-23', calendar: 'HIJRI' });
    expect(toPrehireData(values, ['birth_date']).birth_date).toMatchObject({ hijri: '1420-09-23', calendar_source: 'HIJRI' });
  });

  it('never recomputes a birth date nobody touched', () => {
    const birth_date = { gregorian: '2000-01-01', hijri: '1420-09-23', calendar_source: 'HIJRI' as const };
    expect(toPrehireData(spaceValues({ birth_date }), ['birth_date']).birth_date).toEqual(birth_date);
  });

  it('says what the server would refuse, only for the fields on his form', () => {
    const values = spaceValues({});
    values.text.national_id = '2000000001';
    values.text.iqama_number = '123';
    values.text.mobile = '12';
    values.text.iban = 'SA00';
    values.birth = { value: '2030-01-01', calendar: 'GREGORIAN' };
    values.national_address.postal_code = '123';
    const errors = validateSpace(values, codes, '2026-12-26');
    expect(errors).toEqual({
      national_id: 'people:form.error.national_id_prefix',
      mobile: 'people:form.error.mobile',
      iban: 'people:form.error.iban_format',
      birth_date: 'people:form.error.birth_future',
      'national_address.postal_code': 'people:file.error.fiveDigits',
    });
  });

  it('names what is missing before sending; a paper counts once a file passed the check', () => {
    const values = spaceValues({ first_name_ar: 'ريم' });
    const fields = [
      { code: 'first_name_ar', section: 'PERSONAL' as const, required: true },
      { code: 'emergency_contacts', section: 'EMERGENCY_CONTACTS' as const, required: true },
      { code: 'iban', section: 'BANK' as const, required: false },
    ];
    expect(paperProblem(paper({ usable: 0, being_checked: 0, refused: 1 }))).toBe('REQUIRED');
    expect(paperProblem(paper({ usable: 1, being_checked: 1, refused: 0 }))).toBe('BEING_CHECKED');
    expect(paperProblem(paper({ usable: 2, being_checked: 1, refused: 0 }))).toBeNull();
    expect(paperProblem(paper({ usable: 0, being_checked: 0, refused: 0 }, false))).toBeNull();
    expect(missingForSubmit(values, fields, [paper({ usable: 0, being_checked: 0, refused: 0 })])).toEqual({
      emergency_contacts: 'people:form.error.required',
      'papers.p1': 'people:prehire.space.paper.required',
    });
  });

  it('puts every server refusal on its field and reads the conflicts', () => {
    expect(
      spaceServerErrors([
        { field: 'first_name_ar', code: 'REQUIRED' },
        { field: 'emergency_contacts[1].phone', code: 'INVALID_FORMAT' },
        { field: 'national_address.postal_code', code: 'INVALID_FORMAT' },
        { field: 'papers.p1', code: 'BEING_CHECKED' },
        { field: 'iban', code: 'NOT_ON_FORM' },
      ]),
    ).toEqual({
      first_name_ar: 'people:form.error.required',
      emergency_contacts: 'people:prehire.space.error.entry',
      'national_address.postal_code': 'people:form.error.invalid',
      'papers.p1': 'people:prehire.space.paper.beingChecked',
      iban: 'people:prehire.space.error.notOnForm',
    });
    expect(spaceConflict(failure([{ field: 'version', code: 'CHANGED' }]))).toBe('CHANGED');
    expect(spaceConflict(failure([{ field: 'space', code: 'SUBMITTED' }]))).toBe('SUBMITTED');
    expect(spaceConflict(failure([{ field: 'privacy', code: 'NOT_ACCEPTED' }]))).toBe('NOT_ACCEPTED');
    expect(spaceConflict(failure([{ field: 'version', code: 'NOTICE_CHANGED' }]))).toBe('NOTICE_CHANGED');
    expect(spaceConflict(failure([{ field: 'iban', code: 'INVALID_FORMAT' }], 'VALIDATION_FAILED'))).toBeNull();
  });
});
