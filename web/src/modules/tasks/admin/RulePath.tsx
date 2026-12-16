import { BellIcon, ClipboardPenIcon, SplitIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { usePick } from '@/modules/approvals/approvalsUi';
import { PriorityText } from '../tasksUi';
import { useTasksTranslation } from '../useTasksTranslation';
import { type RequestSources, askable, useConditionText } from './conditionSources';
import { type TaskRuleLine, asksOfLine, isSkippedLine } from './ruleModel';
import { type RuleLookups, useRuleText } from './useRuleLookups';

function Fact({ icon: Icon, children }: { icon: typeof BellIcon; children: ReactNode }) {
  return (
    <span className="flex items-start gap-1.5">
      <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span className="min-w-0">{children}</span>
    </span>
  );
}

/** One step in words: under which condition, what, for whom, by when, what it asks for and who is told. */
export function StepText({
  lines,
  index,
  lookups,
  request,
  opens = false,
}: {
  lines: readonly TaskRuleLine[];
  index: number;
  lookups: RuleLookups;
  request: RequestSources;
  /** Also say after which step it opens (where the steps are not drawn as a path). */
  opens?: boolean;
}) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const text = useRuleText(lookups);
  const conditionText = useConditionText();
  const line = lines[index]!;
  const parent = line.after ? lines[line.after.line] : undefined;
  const sources = [...request.sources, ...(parent ? askable(asksOfLine(parent, lookups.templates), 'result') : [])];
  const condition = conditionText(line.condition, sources, request.loading || lookups.templates === undefined);
  const asks = asksOfLine(line, lookups.templates);
  const told = line.result_to ?? [];
  return (
    <span className="flex min-w-0 flex-col gap-1">
      <span className="font-medium">{text.title(line)}</span>
      <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground">
        <span>{t('rule.for', { who: text.assignee(line) })}</span>
        <span>{line.due.days > 0 ? t('rule.due_in', { count: line.due.days }) : t('rule.due_same_day')}</span>
        {line.priority ? <PriorityText priority={line.priority} /> : null}
      </span>
      {opens ? <span className="text-muted-foreground">{line.after ? t('rule.path.after_step', { n: line.after.line + 1 }) : t('rule.path.at_event')}</span> : null}
      {condition ? <Fact icon={SplitIcon}>{t('rule.path.only_if', { condition })}</Fact> : null}
      {asks.length > 0 ? (
        <Fact icon={ClipboardPenIcon}>{t('rule.path.asks', { fields: asks.map((field) => pick(field.label_ar, field.label_en)).join(t('rule.separator')) })}</Fact>
      ) : null}
      {told.length > 0 ? <Fact icon={BellIcon}>{t('rule.path.told', { who: told.map((spec) => text.person(spec)).join(t('rule.separator')) })}</Fact> : null}
      {isSkippedLine(line) ? <span className="text-muted-foreground">{t('rule.step_skipped')}</span> : null}
    </span>
  );
}

/** The steps of a rule as a path: what opens at once, and under each step what opens when it is done. */
export function RulePath({ lines, lookups, request }: { lines: readonly TaskRuleLine[]; lookups: RuleLookups; request: RequestSources }) {
  const { t } = useTasksTranslation();
  const after = (parent: number | null) => lines.flatMap((line, index) => ((line.after?.line ?? null) === parent ? [index] : []));
  const branch = (parent: number | null, depth: number): ReactNode => {
    const steps = after(parent);
    if (steps.length === 0) return null;
    const list = (
      <ol className="flex flex-col gap-3">
        {steps.map((index) => (
          <li key={index} className="flex flex-col gap-2">
            <span className="flex gap-2">
              {lines.length > 1 ? (
                <span className="flex size-6 shrink-0 items-center justify-center rounded-full border border-border bg-muted text-xs font-medium tabular-nums">{index + 1}</span>
              ) : null}
              <StepText lines={lines} index={index} lookups={lookups} request={request} />
            </span>
            {branch(index, depth + 1)}
          </li>
        ))}
      </ol>
    );
    if (parent === null) return list;
    // Deeper steps stop moving inwards: a phone has no room for it.
    return (
      <div className={depth <= 3 ? 'ms-3 flex flex-col gap-2 border-s-2 border-border ps-4' : 'flex flex-col gap-2'}>
        <span className="text-xs font-medium text-muted-foreground">{t('rule.path.then', { n: parent + 1 })}</span>
        {list}
      </div>
    );
  };
  return branch(null, 0);
}
