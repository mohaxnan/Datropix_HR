import type { PrehireData, PrehireFormField, PrehirePaper, PrehireSection } from './prehireApi';
import { NAME_CODES, type SpaceValues, codeOfPath, fieldsOf, filled, paperProblem } from './prehireModel';

/**
 * The new hire's form as steps (T-0264 S3, spec ux/19 §2 and §5): which steps his form has, the state of each, and
 * where he goes back in. Pure: the page keeps one set of values for the whole form; a step is only a view of it.
 */

export type StepId = 'names' | 'identity' | 'personal' | 'address' | 'bank' | 'emergency' | 'family' | 'education' | 'papers' | 'review';

export interface Step {
  id: StepId;
  /** The asked fields shown on this step, in form order (none for `papers` and `review`). */
  fields: readonly PrehireFormField[];
  /** i18n keys (`people:` namespace). */
  titleKey: string;
  hintKey: string;
}

/** The step shown for each section other than PERSONAL (which may split, §2 rule 2). */
const SECTION_STEP: ReadonlyArray<[Exclude<PrehireSection, 'PERSONAL' | 'PAPERS'>, StepId]> = [
  ['ADDRESS', 'address'],
  ['BANK', 'bank'],
  ['EMERGENCY_CONTACTS', 'emergency'],
  ['DEPENDANTS', 'family'],
  ['EDUCATION', 'education'],
];

const NAMES: ReadonlySet<string> = new Set(NAME_CODES);

const sectionStep = (id: StepId, section: PrehireSection, fields: readonly PrehireFormField[]): Step => ({
  id,
  fields,
  titleKey: `prehire.section.${section}`,
  hintKey: `prehire.sectionHint.${section}`,
});

/** The steps of his form, in order; the review is always last. */
export function stepsOf(space: { sections: readonly PrehireSection[]; fields: readonly PrehireFormField[]; papers: readonly PrehirePaper[] }): Step[] {
  const steps: Step[] = [];
  const asked = (section: PrehireSection) => space.sections.includes(section);
  if (asked('PERSONAL')) {
    const personal = fieldsOf(space.fields, 'PERSONAL');
    const names = personal.filter((field) => NAMES.has(field.code));
    const identity = personal.filter((field) => !NAMES.has(field.code));
    if (names.length > 0 && identity.length > 0) {
      steps.push({ id: 'names', fields: names, titleKey: 'prehire.steps.title.names', hintKey: 'prehire.steps.hint.names' });
      steps.push({ id: 'identity', fields: identity, titleKey: 'prehire.steps.title.identity', hintKey: 'prehire.steps.hint.identity' });
    } else if (personal.length > 0) steps.push(sectionStep('personal', 'PERSONAL', personal));
  }
  for (const [section, id] of SECTION_STEP) {
    const fields = fieldsOf(space.fields, section);
    if (asked(section) && fields.length > 0) steps.push(sectionStep(id, section, fields));
  }
  if (asked('PAPERS') && space.papers.length > 0) steps.push(sectionStep('papers', 'PAPERS', []));
  steps.push({ id: 'review', fields: [], titleKey: 'prehire.steps.title.review', hintKey: 'prehire.steps.hint.review' });
  return steps;
}

export type StepState = 'DONE' | 'EMPTY' | 'MISSING' | 'CHECKING' | 'OPTIONAL';

/** A paper "has something" once one of its files is kept (being checked or passed); a refused file does not count. */
const hasFile = (paper: PrehirePaper) => paper.files.usable > 0;

/** The state of a step from the values in memory and the papers as last read (§5); null for the review. */
export function stepState(step: Step, values: SpaceValues, papers: readonly PrehirePaper[]): StepState | null {
  if (step.id === 'review') return null;
  const onPapers = step.id === 'papers';
  const required = onPapers ? papers.some((paper) => paper.required) : step.fields.some((field) => field.required);
  const anything = onPapers ? papers.some(hasFile) : step.fields.some((field) => filled(values, field.code));
  const problems = onPapers ? papers.map(paperProblem) : [];
  const empty = step.fields.some((field) => field.required && !filled(values, field.code)) || problems.includes('REQUIRED');
  if (required && !anything) return 'EMPTY';
  if (empty) return 'MISSING';
  if (problems.includes('BEING_CHECKED')) return 'CHECKING';
  if (anything) return 'DONE';
  return 'OPTIONAL';
}

/** Nothing saved yet (§10 A2): no value in his saved data and no paper with a file. */
export function nothingSaved(data: PrehireData, papers: readonly PrehirePaper[]): boolean {
  const values = Object.values(data as Record<string, unknown>).filter((value) => value !== null && value !== undefined);
  return values.length === 0 && !papers.some((paper) => paper.files.usable + paper.files.refused > 0);
}

/** `?step=` of the address, or null. */
export function stepParam(search: string): string | null {
  return new URLSearchParams(search).get('step');
}

/** The step to open when the address names none (or one not on his form): null = the start screen (§4.1, D6). */
export function resumeStep(
  steps: readonly Step[],
  values: SpaceValues,
  papers: readonly PrehirePaper[],
  { atStart }: { atStart: boolean },
): StepId | null {
  if (atStart) return null;
  const open = steps.find((step) => {
    const state = stepState(step, values, papers);
    return state === 'MISSING' || state === 'EMPTY';
  });
  return open?.id ?? 'review';
}

/** The step that holds a field path (`national_address.city`, `papers.<id>`, `dependants[0].name`), or null. */
export function stepOfPath(steps: readonly Step[], path: string): Step | null {
  if (path.startsWith('papers.')) return steps.find((step) => step.id === 'papers') ?? null;
  const code = codeOfPath(path);
  return steps.find((step) => step.fields.some((field) => field.code === code)) ?? null;
}

/** The paths of `errors` in the order of the steps, then of the fields (the first named is shown first). */
export function orderedPaths(steps: readonly Step[], errors: Record<string, string>): string[] {
  const rank = (path: string) => {
    const step = stepOfPath(steps, path);
    if (!step) return [steps.length, 0] as const;
    const field = step.fields.findIndex((one) => one.code === codeOfPath(path));
    return [steps.indexOf(step), field] as const;
  };
  return Object.keys(errors).sort((a, b) => {
    const [stepA, fieldA] = rank(a);
    const [stepB, fieldB] = rank(b);
    return stepA - stepB || fieldA - fieldB;
  });
}
