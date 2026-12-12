import { describe, expect, it } from 'vitest';
import {
  emptyLetterForm,
  insertPlaceholder,
  placeholderTokens,
  tidyVerificationCode,
  unknownPlaceholders,
  validateLetterRequest,
  validateTemplate,
  verifyOutcome,
} from './lettersModel';
import { isPublicPath, readVerifyPath } from './paths';

describe('validateLetterRequest', () => {
  it('sends a salary certificate with no addressee', () => {
    const { errors, body } = validateLetterRequest({ ...emptyLetterForm('AR'), addressee: 'ignored' }, { onBehalf: false });
    expect(errors).toEqual({});
    expect(body).toEqual({ letter_type: 'SALARY_CERTIFICATE', language: 'AR', addressee: null, purpose: null });
  });

  it('needs the country / bank for embassy and salary transfer letters', () => {
    for (const letter_type of ['EMBASSY', 'SALARY_TRANSFER'] as const) {
      expect(validateLetterRequest({ ...emptyLetterForm('EN'), letter_type, addressee: '  ' }, { onBehalf: false }).errors).toEqual({
        addressee: 'form.required',
      });
    }
    const { body } = validateLetterRequest({ ...emptyLetterForm('EN'), letter_type: 'EMBASSY', addressee: ' Embassy ' }, { onBehalf: false });
    expect(body?.addressee).toBe('Embassy');
  });

  it('needs a purpose for a NOC and the employee when filing for someone', () => {
    expect(validateLetterRequest({ ...emptyLetterForm('AR'), letter_type: 'NOC' }, { onBehalf: true }).errors).toEqual({
      purpose: 'form.required',
      employee_id: 'form.required',
    });
    const { body } = validateLetterRequest({ ...emptyLetterForm('AR'), letter_type: 'NOC', purpose: 'x', employee_id: 'e1' }, { onBehalf: true });
    expect(body).toMatchObject({ employee_id: 'e1', purpose: 'x' });
  });

  it('refuses text past the server limits', () => {
    const errors = validateLetterRequest(
      { ...emptyLetterForm('AR'), letter_type: 'EMBASSY', addressee: 'a'.repeat(201), purpose: 'b'.repeat(501) },
      { onBehalf: false },
    ).errors;
    expect(errors).toEqual({ addressee: 'form.tooLong', purpose: 'form.tooLong' });
  });
});

describe('placeholders', () => {
  it('reads tokens like the server (trimmed, unclosed → "{{")', () => {
    expect(placeholderTokens('Dear {{ employee.name }}, {{salary.total}} and {{oops')).toEqual(['employee.name', 'salary.total', '{{']);
  });

  it('lists unknown placeholders once', () => {
    expect(unknownPlaceholders('{{a}} {{b}} {{a}} {{c}}', ['b'])).toEqual(['a', 'c']);
  });

  it('validates a template', () => {
    expect(validateTemplate({ title: ' ', body: '', active: true }, [])).toEqual({ title: 'form.required', body: 'form.required' });
    expect(validateTemplate({ title: 'T', body: 'Hi {{x}}', active: true }, ['y'])).toEqual({ body: 'templates.error.unknown' });
    expect(validateTemplate({ title: 'T', body: 'Hi {{y}}', active: false }, ['y'])).toEqual({});
  });

  it('inserts at the caret, replacing a selection', () => {
    expect(insertPlaceholder('Hello world', 'employee.name', 6, 11)).toEqual({ text: 'Hello {{employee.name}}', caret: 23 });
    expect(insertPlaceholder('ab', 'k', 99, 99)).toEqual({ text: 'ab{{k}}', caret: 7 });
  });
});

describe('verification', () => {
  it('tidies a typed code', () => {
    expect(tidyVerificationCode(' abcd efgh-jkmn pqrs ')).toBe('ABCD-EFGH-JKMN-PQRS');
    expect(tidyVerificationCode('--')).toBe('');
  });

  it('maps the public answer', () => {
    expect(verifyOutcome({ valid: true, letter_type: 'NOC' })).toBe('VALID');
    expect(verifyOutcome({ valid: false, letter_type: 'NOC' })).toBe('REVOKED');
    expect(verifyOutcome({ valid: false, letter_type: null })).toBe('NOT_VALID');
  });

  it('reads the public paths', () => {
    expect(readVerifyPath('/verify/ABCD-EFGH')).toBe('ABCD-EFGH');
    expect(readVerifyPath('/verify')).toBe('');
    expect(isPublicPath('/verify')).toBe(true);
    expect(isPublicPath('/verify/x')).toBe(true);
    expect(isPublicPath('/verifyx')).toBe(false);
  });
});
