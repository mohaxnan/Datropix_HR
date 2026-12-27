import { describe, expect, it } from 'vitest';
import type { PrehireFormField, PrehirePaper, PrehireSection } from './prehireApi';
import { CATALOGUE, spaceValues } from './prehireModel';
import { nothingSaved, orderedPaths, resumeStep, stepOfPath, stepParam, stepState, stepsOf } from './stepsModel';

// T-0264 S3 (spec ux/19 §2, §4.1, §5): the steps of the new hire's form, their states and where he goes back in.

const field = (code: string, required = false): PrehireFormField => ({
  code,
  section: CATALOGUE.find((one) => one.code === code)!.section,
  required,
});
const paper = (id: string, required: boolean, files: Partial<PrehirePaper['files']> = {}): PrehirePaper => ({
  id,
  name_ar: 'صورة الهوية',
  name_en: 'Copy of the ID',
  required,
  files: { usable: 0, being_checked: 0, refused: 0, ...files },
});
const form = (sections: PrehireSection[], fields: PrehireFormField[], papers: PrehirePaper[] = []) => ({ sections, fields, papers });
const ids = (space: ReturnType<typeof form>) => stepsOf(space).map((step) => step.id);
const stepOf = (space: ReturnType<typeof form>, id: string) => stepsOf(space).find((step) => step.id === id)!;

describe('stepsOf', () => {
  it('splits PERSONAL into names and identity when both groups are asked, and ends on the review', () => {
    const space = form(['PERSONAL', 'BANK'], [field('first_name_ar', true), field('family_name_en'), field('mobile'), field('iban')]);
    expect(ids(space)).toEqual(['names', 'identity', 'bank', 'review']);
    expect(stepOf(space, 'names').fields.map((one) => one.code)).toEqual(['first_name_ar', 'family_name_en']);
    expect(stepOf(space, 'identity').fields.map((one) => one.code)).toEqual(['mobile']);
    expect(stepOf(space, 'names').titleKey).toBe('prehire.steps.title.names');
    expect(stepOf(space, 'bank').titleKey).toBe('prehire.section.BANK');
  });

  it('keeps PERSONAL as one step when one of the two groups is empty', () => {
    expect(ids(form(['PERSONAL'], [field('first_name_ar'), field('family_name_ar')]))).toEqual(['personal', 'review']);
    expect(ids(form(['PERSONAL'], [field('mobile')]))).toEqual(['personal', 'review']);
    expect(stepOf(form(['PERSONAL'], [field('mobile')]), 'personal').hintKey).toBe('prehire.sectionHint.PERSONAL');
  });

  it('skips a section HR picked with no field on his form, in form order', () => {
    const space = form(['PERSONAL', 'ADDRESS', 'EMERGENCY_CONTACTS', 'DEPENDANTS', 'EDUCATION'], [field('qualifications'), field('national_address'), field('emergency_contacts')]);
    expect(ids(space)).toEqual(['address', 'emergency', 'education', 'review']);
  });

  it('has a papers step only when there are papers', () => {
    expect(ids(form(['PAPERS'], []))).toEqual(['review']);
    expect(ids(form(['PAPERS'], [], [paper('p1', true)]))).toEqual(['papers', 'review']);
    // Papers not picked by HR are not asked, whatever the list says.
    expect(ids(form(['BANK'], [field('iban')], [paper('p1', true)]))).toEqual(['bank', 'review']);
  });
});

describe('stepState', () => {
  const space = form(['PERSONAL', 'EMERGENCY_CONTACTS', 'BANK', 'PAPERS'], [field('first_name_ar', true), field('mobile'), field('iban'), field('emergency_contacts')], [paper('p1', true), paper('p2', false)]);
  const names = stepOf(space, 'names');
  const bank = stepOf(space, 'bank');
  const papers = stepOf(space, 'papers');

  it('EMPTY: required items and nothing filled yet', () => {
    expect(stepState(names, spaceValues({}), [])).toBe('EMPTY');
    expect(stepState(papers, spaceValues({}), space.papers)).toBe('EMPTY');
  });

  it('MISSING: something filled but a required item is empty', () => {
    const twoNames = form(['PERSONAL'], [field('first_name_ar', true), field('family_name_ar', true), field('mobile')]);
    expect(stepState(stepOf(twoNames, 'names'), spaceValues({ first_name_ar: 'سعيد' }), [])).toBe('MISSING');
    // An optional paper has a file; the required one has none.
    expect(stepState(papers, spaceValues({}), [paper('p1', true), paper('p2', false, { usable: 1 })])).toBe('MISSING');
  });

  it('CHECKING: the only problem is a required paper whose file is still being checked', () => {
    expect(stepState(papers, spaceValues({}), [paper('p1', true, { usable: 1, being_checked: 1 }), paper('p2', false)])).toBe('CHECKING');
  });

  it('DONE: nothing required is empty and something is there', () => {
    expect(stepState(names, spaceValues({ first_name_ar: 'سعيد' }), [])).toBe('DONE');
    expect(stepState(bank, spaceValues({ iban: 'SA0380000000608010167519' }), [])).toBe('DONE');
    expect(stepState(papers, spaceValues({}), [paper('p1', true, { usable: 1 }), paper('p2', false)])).toBe('DONE');
  });

  it('OPTIONAL: nothing required and nothing filled; the review has no state', () => {
    expect(stepState(bank, spaceValues({}), [])).toBe('OPTIONAL');
    expect(stepState(stepOf(space, 'emergency'), spaceValues({}), [])).toBe('OPTIONAL');
    expect(stepState(stepOf(space, 'review'), spaceValues({}), [])).toBeNull();
  });
});

describe('where he goes back in', () => {
  const space = form(['PERSONAL', 'BANK'], [field('first_name_ar', true), field('mobile', true), field('iban')]);
  const steps = stepsOf(space);

  it('opens the start screen when nothing is saved yet, or the file was sent back', () => {
    expect(nothingSaved({}, [])).toBe(true);
    expect(nothingSaved({ first_name_ar: null }, [paper('p1', true)])).toBe(true);
    expect(nothingSaved({ first_name_ar: 'سعيد' }, [])).toBe(false);
    expect(nothingSaved({}, [paper('p1', true, { refused: 1 })])).toBe(false);
    expect(resumeStep(steps, spaceValues({ first_name_ar: 'سعيد' }), [], { atStart: true })).toBeNull();
  });

  it('else the first step that is MISSING or EMPTY, else the review', () => {
    expect(resumeStep(steps, spaceValues({ first_name_ar: 'سعيد' }), [], { atStart: false })).toBe('identity');
    expect(resumeStep(steps, spaceValues({ iban: 'SA0380000000608010167519' }), [], { atStart: false })).toBe('names');
    expect(resumeStep(steps, spaceValues({ first_name_ar: 'سعيد', mobile: '0501234567' }), [], { atStart: false })).toBe('review');
  });

  it('reads the step from the address; an unknown id names no step', () => {
    expect(stepParam('?step=bank')).toBe('bank');
    expect(stepParam('')).toBeNull();
    const unknown = stepParam('?step=salary');
    expect(steps.find((step) => step.id === unknown)).toBeUndefined();
    // A step not on this form (the address of another form) is unknown too.
    expect(steps.find((step) => step.id === stepParam('?step=papers'))).toBeUndefined();
  });

  it('finds the step of a field path and orders problems by step, then by field', () => {
    const withPapers = stepsOf(form(['PERSONAL', 'ADDRESS', 'PAPERS'], [field('first_name_ar'), field('mobile'), field('national_address')], [paper('p1', true)]));
    expect(stepOfPath(withPapers, 'national_address.city')?.id).toBe('address');
    expect(stepOfPath(withPapers, 'papers.p1')?.id).toBe('papers');
    expect(stepOfPath(withPapers, 'iban')).toBeNull();
    expect(orderedPaths(withPapers, { 'papers.p1': 'x', mobile: 'x', 'national_address.city': 'x', first_name_ar: 'x' })).toEqual([
      'first_name_ar',
      'mobile',
      'national_address.city',
      'papers.p1',
    ]);
  });
});
