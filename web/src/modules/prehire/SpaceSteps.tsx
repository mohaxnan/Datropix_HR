import { CircleAlertIcon, CircleCheckIcon, CircleDashedIcon, CircleIcon, HourglassIcon, type LucideIcon, MessageSquareWarningIcon, PencilIcon } from 'lucide-react';
import { type MouseEvent, type ReactNode, type Ref, useId } from 'react';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { PREHIRE_PATHS } from './paths';
import type { PrehireData, PrehireOwn, PrehirePaper } from './prehireApi';
import { type SpaceErrors, codeOfPath, paperProblem } from './prehireModel';
import { valueOf } from './reviewModel';
import { FieldValue } from './ReviewParts';
import { type Step, type StepId, type StepState, orderedPaths, stepOfPath } from './stepsModel';

/**
 * The parts of the new hire's step-by-step form (T-0264 S3, spec ux/19): where he is, the list of steps, the start
 * screen, the review blocks and the "still missing" box. Imported only by the lazy `PrehireSpacePage`.
 */

declare module 'react' {
  interface CSSProperties {
    '--step-share'?: string;
  }
}

export const stepHref = (id: StepId) => `${PREHIRE_PATHS.space}?step=${id}`;

/** Opens a step in the page; a new tab / modified click is left to the browser (the link is a real address). */
function StepLink({ id, onOpen, className, children, ...props }: { id: StepId; onOpen: (id: StepId) => void; className?: string; children: ReactNode; 'aria-current'?: 'step' }) {
  function click(event: MouseEvent<HTMLAnchorElement>) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    onOpen(id);
  }
  return (
    <a href={stepHref(id)} onClick={click} className={className} {...props}>
      {children}
    </a>
  );
}

const STATE_ICON: Record<StepState, LucideIcon> = {
  DONE: CircleCheckIcon,
  MISSING: CircleAlertIcon,
  CHECKING: HourglassIcon,
  OPTIONAL: CircleDashedIcon,
  EMPTY: CircleIcon,
};
const STATE_TONE: Record<StepState, string> = {
  DONE: 'text-success-fg',
  MISSING: 'text-warning-fg',
  CHECKING: 'text-info-fg',
  OPTIONAL: 'text-muted-foreground',
  EMPTY: 'text-muted-foreground',
};

/** A step's state as a word with an icon beside it (the colour is never alone). */
export function StateWord({ state }: { state: StepState }) {
  const { t } = usePeopleTranslation();
  const Icon = STATE_ICON[state];
  return (
    <span className={cn('inline-flex items-center gap-1.5 text-sm', STATE_TONE[state])}>
      <Icon aria-hidden="true" className="size-4 shrink-0" />
      {t(`prehire.steps.state.${state}`)}
    </span>
  );
}

export type StepStates = ReadonlyMap<StepId, StepState | null>;

/** "Step 3 of 7", a bar that only shows it, and the list of all steps (closed by default). */
export function ProgressLine({
  steps,
  current,
  states,
  progressId,
  onOpen,
}: {
  steps: readonly Step[];
  current: StepId;
  states: StepStates;
  progressId: string;
  onOpen: (id: StepId) => void;
}) {
  const { t } = usePeopleTranslation();
  const at = steps.findIndex((step) => step.id === current) + 1;
  return (
    <div className="flex flex-col gap-2">
      <p id={progressId} className="text-sm font-medium">
        {t('prehire.steps.progress', { n: at, total: steps.length })}
      </p>
      <div aria-hidden="true" className="h-2 overflow-hidden rounded-full bg-muted">
        <div className="h-full w-(--step-share) rounded-full bg-primary" style={{ '--step-share': `${(at / steps.length) * 100}%` }} />
      </div>
      <details className="text-sm">
        <summary className="flex min-h-(--control-height) cursor-pointer items-center font-medium text-primary">{t('prehire.steps.allSteps')}</summary>
        <ol className="mt-1 flex flex-col gap-1">
          {steps.map((step, index) => {
            const here = step.id === current;
            const state = states.get(step.id) ?? null;
            return (
              <li key={step.id}>
                <StepLink
                  id={step.id}
                  onOpen={onOpen}
                  aria-current={here ? 'step' : undefined}
                  className={cn(
                    'flex min-h-(--control-height) flex-wrap items-center gap-x-3 gap-y-1 rounded-input px-2 py-1 hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                    here && 'bg-muted font-semibold',
                  )}
                >
                  <span aria-hidden="true" className="w-5 text-muted-foreground">
                    {index + 1}
                  </span>
                  <span className="flex-1">
                    {t(step.titleKey)}
                    {here ? <span className="sr-only"> {t('prehire.steps.current')}</span> : null}
                  </span>
                  {state ? <StateWord state={state} /> : null}
                </StepLink>
              </li>
            );
          })}
        </ol>
      </details>
    </div>
  );
}

/** HR sent his file back (T-0264 S2): its reason as written (never as HTML), shown while the file is with him again. */
export function ReturnedNote({ returned, headingLevel = 2 }: { returned: NonNullable<PrehireOwn['returned']>; headingLevel?: 2 | 3 }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const headingId = useId();
  const Heading = headingLevel === 2 ? 'h2' : 'h3';
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2 rounded-card border border-warning-border bg-warning-bg p-4 text-warning-fg">
      <Heading id={headingId} className="flex items-center gap-2 text-base font-semibold">
        <MessageSquareWarningIcon className="size-5" aria-hidden="true" />
        {t('prehire.space.returned.title')}
      </Heading>
      <p className="text-sm">{t('prehire.space.returned.when', { date: dates.instant(returned.returned_at) })}</p>
      <blockquote className="whitespace-pre-line border-s-4 border-warning-border ps-3 text-sm text-foreground">{returned.reason}</blockquote>
      <p className="text-sm">{t('prehire.space.returned.next')}</p>
    </section>
  );
}

/** The returned note folded under the progress line of a data step. */
export function FoldedReturnedNote({ returned }: { returned: NonNullable<PrehireOwn['returned']> }) {
  const { t } = usePeopleTranslation();
  return (
    <details className="text-sm">
      <summary className="flex min-h-(--control-height) cursor-pointer items-center font-medium text-warning-fg">{t('prehire.steps.returnedNote')}</summary>
      <div className="mt-2">
        <ReturnedNote returned={returned} headingLevel={3} />
      </div>
    </details>
  );
}

/** Before the first step (nothing saved yet) or after HR sent the file back: what is asked, and one action. */
export function StartScreen({
  steps,
  states,
  returned,
  headingRef,
  onStart,
}: {
  steps: readonly Step[];
  states: StepStates;
  returned: PrehireOwn['returned'];
  headingRef: Ref<HTMLHeadingElement>;
  onStart: () => void;
}) {
  const { t } = usePeopleTranslation();
  return (
    <div className="flex flex-col gap-6">
      {returned ? <ReturnedNote returned={returned} /> : null}
      <section aria-labelledby="prehire-start" className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
        <h2 id="prehire-start" ref={headingRef} tabIndex={-1} className="text-lg font-semibold outline-none">
          {t('prehire.steps.start.title')}
        </h2>
        <p className="max-w-prose text-sm">{t('prehire.steps.start.text')}</p>
        <ol className="flex flex-col gap-3">
          {steps.map((step, index) => {
            const state = returned ? (states.get(step.id) ?? null) : null;
            return (
              <li key={step.id} className="flex gap-3">
                <span aria-hidden="true" className="w-5 shrink-0 text-sm font-semibold text-muted-foreground">
                  {index + 1}
                </span>
                <span className="flex flex-1 flex-col gap-0.5">
                  <span className="text-sm font-semibold">{t(step.titleKey)}</span>
                  <span className="text-sm text-muted-foreground">{t(step.hintKey)}</span>
                  {state ? <StateWord state={state} /> : null}
                </span>
              </li>
            );
          })}
        </ol>
        <Button type="button" className="w-full sm:w-auto sm:self-start" onClick={onStart}>
          {t(returned ? 'prehire.steps.start.review' : 'prehire.steps.start.begin')}
        </Button>
      </section>
    </div>
  );
}

/** One line per problem: the step and the field or paper, each a link that opens that step on it. */
export function ProblemLinks({ steps, errors, papers, onOpen }: { steps: readonly Step[]; errors: SpaceErrors; papers: readonly PrehirePaper[]; onOpen: (id: StepId, path: string) => void }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const seen = new Set<string>();
  const lines: Array<{ key: string; step: Step; path: string; item: string; checking: boolean }> = [];
  for (const path of orderedPaths(steps, errors)) {
    const step = stepOfPath(steps, path);
    const key = path.startsWith('papers.') ? path : codeOfPath(path);
    if (!step || seen.has(key)) continue;
    seen.add(key);
    const paper = path.startsWith('papers.') ? papers.find((one) => `papers.${one.id}` === path) : undefined;
    const item = paper ? pick(paper.name_ar, paper.name_en) : t(`prehire.field.${key}`);
    const checking = errors[path] === 'people:prehire.space.paper.beingChecked';
    lines.push({ key, step, path, item, checking });
  }
  return (
    <ul className="flex list-disc flex-col gap-1 ps-5">
      {lines.map(({ key, step, path, item, checking }) => (
        <li key={key}>
          <StepLink id={step.id} onOpen={(id) => onOpen(id, path)} className="inline-flex min-h-(--control-height) items-center text-primary underline underline-offset-2">
            {t(checking ? 'prehire.steps.review.checkingItem' : 'prehire.steps.review.missingItem', { step: t(step.titleKey), item })}
          </StepLink>
        </li>
      ))}
    </ul>
  );
}

/** A refused save whose problem is only in another step: nothing was saved, and a link to that step. */
export function ProblemElsewhere({ step, path, onOpen }: { step: Step; path: string; onOpen: (id: StepId, path: string) => void }) {
  const { t } = usePeopleTranslation();
  const title = t(step.titleKey);
  return (
    <span className="flex flex-col gap-1">
      <span>{t('prehire.steps.problemElsewhere', { step: title })}</span>
      <StepLink id={step.id} onOpen={(id) => onOpen(id, path)} className="inline-flex min-h-(--control-height) items-center font-medium underline underline-offset-2">
        {t('prehire.steps.openStep', { step: title })}
      </StepLink>
    </span>
  );
}

type PaperLook = 'CLEAN' | 'CHECKING' | 'NONE';
const paperLook = (paper: PrehirePaper): PaperLook =>
  paper.files.usable - paper.files.being_checked > 0 ? 'CLEAN' : paper.files.being_checked > 0 ? 'CHECKING' : 'NONE';

/** One block per step on the review: its title, its state, what he entered (as it will be sent) and "Edit". */
export function ReviewBlocks({
  steps,
  states,
  data,
  papers,
  onEdit,
}: {
  steps: readonly Step[];
  states: StepStates;
  data: PrehireData;
  papers: readonly PrehirePaper[];
  onEdit: (id: StepId) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  return (
    <div className="flex flex-col gap-4">
      {steps
        .filter((step) => step.id !== 'review')
        .map((step) => {
          const state = states.get(step.id) ?? null;
          const shown = step.fields.filter((field) => field.required || valueOf(data, field.code) !== null);
          const headingId = `review-${step.id}`;
          return (
            <section key={step.id} aria-labelledby={headingId} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 id={headingId} className="text-base font-semibold">
                  {t(step.titleKey)}
                </h3>
                {state ? <StateWord state={state} /> : null}
              </div>
              {step.id === 'papers' ? (
                <dl className="flex flex-col gap-2 text-sm">
                  {papers.map((paper) => (
                    <div key={paper.id} className="flex flex-wrap gap-x-2">
                      <dt className="font-medium">
                        {pick(paper.name_ar, paper.name_en)}
                        {paper.required ? <> {t('prehire.steps.paper.requiredTag')}</> : null}:
                      </dt>
                      <dd className={paper.required && paperProblem(paper) ? 'text-warning-fg' : undefined}>{t(`prehire.steps.paper.${paperLook(paper)}`)}</dd>
                    </div>
                  ))}
                </dl>
              ) : state === 'OPTIONAL' || shown.length === 0 ? (
                <p className="text-sm text-muted-foreground">{t('prehire.steps.review.nothing')}</p>
              ) : (
                <dl className="flex flex-col gap-2 text-sm">
                  {shown.map((field) => (
                    <div key={field.code} className="flex flex-col gap-0.5 sm:flex-row sm:gap-2">
                      <dt className="font-medium">{t(`prehire.field.${field.code}`)}:</dt>
                      <dd className={valueOf(data, field.code) === null ? 'text-warning-fg' : undefined}>
                        {valueOf(data, field.code) === null ? t('prehire.steps.review.requiredEmpty') : <FieldValue code={field.code} data={data} />}
                      </dd>
                    </div>
                  ))}
                </dl>
              )}
              <div>
                <Button type="button" size="sm" variant="outline" onClick={() => onEdit(step.id)}>
                  <PencilIcon aria-hidden="true" />
                  {t('prehire.steps.review.edit')}
                  <span className="sr-only">{t('prehire.steps.review.editStep', { step: t(step.titleKey) })}</span>
                </Button>
              </div>
            </section>
          );
        })}
    </div>
  );
}
