import { describe, expect, it } from 'vitest';
import { documentValues, switchCalendar, toDocumentInput } from './documentForm';
import type { IdentityDocument } from './peopleTypes';

const stored = {
  id: 'd1',
  document_type: 'PASSPORT',
  number: 'A1234567',
  issue_date: { gregorian: '2024-03-10', hijri: null, calendar_source: 'GREGORIAN' },
  // The day printed on the paper, one day away from our own calendar.
  expiry_date: { gregorian: '2029-03-16', hijri: '1450-11-01', calendar_source: 'HIJRI' },
  issue_place: null,
} as unknown as IdentityDocument;

describe('identity document: the save replaces the whole record', () => {
  it('sends the dates nobody touched as they were stored, each in its own calendar', () => {
    const input = toDocumentInput({ ...documentValues(stored), issue_place: 'Riyadh' }, stored);
    expect(input.issue_date).toEqual(stored.issue_date);
    expect(input.expiry_date).toEqual(stored.expiry_date);
  });

  it('sends a date typed anew, or read in the other calendar, as it stands on the form', () => {
    const values = documentValues(stored);
    expect(toDocumentInput({ ...values, expiry_date: '1450-11-05' }, stored)).toMatchObject({ issue_date: stored.issue_date, expiry_date: { hijri: '1450-11-05', calendar_source: 'HIJRI' } });
    expect(toDocumentInput(switchCalendar(values, 'GREGORIAN'), stored).expiry_date).toMatchObject({ hijri: null, calendar_source: 'GREGORIAN' });
  });
});
