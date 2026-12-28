import { ArrowDownIcon, ArrowUpIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { moveItem } from '@/modules/approvals/approvalsForms';
import { useTasksTranslation } from '../useTasksTranslation';
import { LineFields, type LineLimits } from './LineFields';
import { StepText } from './RulePath';
import type { RequestSources } from './conditionSources';
import { LINES_MAX, type LineDraft, type RuleErrors, apiLines, canMove, removeLine } from './ruleModel';
import type { RuleLookups } from './useRuleLookups';

/** True when the server or the form refused something of the step at `index`. */
export const errorsAt = (index: number, found: RuleErrors) => Object.keys(found).some((field) => field.startsWith(`lines[${index}]`));

/**
 * The steps of a rule or of a plan: one is written at a time, the others are read as sentences; move, remove,
 * add. `limits` leaves out what the server refuses for this kind of rule (an exit plan has no «opens after»).
 */
export function StepsEditor({
  lines,
  errors,
  message,
  openStep,
  onOpenStep,
  onChange,
  onReorder,
  onAdd,
  lookups,
  request,
  oneType,
  limits,
}: {
  lines: readonly LineDraft[];
  errors: RuleErrors;
  message: (code: string | undefined, params?: Record<string, unknown>) => string | undefined;
  /** `key` of the step being written. */
  openStep: number | null;
  onOpenStep: (key: number | null) => void;
  onChange: (change: (lines: readonly LineDraft[]) => LineDraft[]) => void;
  /** A change of positions: the errors are named by position, so the caller drops them. */
  onReorder: (change: (lines: readonly LineDraft[]) => LineDraft[]) => void;
  /** `after` = the `key` of the step the new one opens after; null = with the event. */
  onAdd: (after: number | null) => void;
  lookups: RuleLookups;
  request: RequestSources;
  oneType: boolean;
  limits?: LineLimits;
}) {
  const { t } = useTasksTranslation();
  const steps = apiLines(lines);
  const whole = message(errors.lines, { max: LINES_MAX });
  return (
    <>
      {whole ? <p className="text-xs font-medium text-danger-fg">{whole}</p> : null}
      <ol className="flex flex-col gap-4">
        {lines.map((line, index) => {
          const n = index + 1;
          const open = openStep === line.key;
          return (
            <li key={line.key}>
              <div role="group" aria-label={t('rule.form.step', { n })} className="flex min-w-0 flex-col gap-4 rounded-card border border-border bg-background p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="text-sm font-semibold">{t('rule.form.step', { n })}</h3>
                  <div className="flex flex-wrap items-center gap-1">
                    {open && lines.length === 1 ? null : (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        aria-expanded={open}
                        aria-label={t(open ? 'rule.form.close_step' : 'rule.form.open_step', { n })}
                        onClick={() => onOpenStep(open ? null : line.key)}
                      >
                        {open ? null : <PencilIcon aria-hidden="true" />}
                        {t(open ? 'rule.form.close' : 'rule.edit')}
                      </Button>
                    )}
                    {lines.length > 1 ? (
                      <>
                        {([-1, 1] as const).map((delta) => (
                          <Button
                            key={delta}
                            type="button"
                            size="icon"
                            variant="ghost"
                            aria-label={t(delta < 0 ? 'rule.form.move_up' : 'rule.form.move_down', { n })}
                            disabled={!canMove(lines, index, delta)}
                            onClick={() => onReorder((all) => moveItem([...all], index, delta))}
                          >
                            {delta < 0 ? <ArrowUpIcon aria-hidden="true" /> : <ArrowDownIcon aria-hidden="true" />}
                          </Button>
                        ))}
                        <Button type="button" size="icon" variant="ghost" aria-label={t('rule.form.remove_step', { n })} onClick={() => onReorder((all) => removeLine(all, line.key))}>
                          <Trash2Icon aria-hidden="true" />
                        </Button>
                      </>
                    ) : null}
                  </div>
                </div>
                {open ? (
                  <LineFields
                    line={line}
                    lines={lines}
                    index={index}
                    lookups={lookups}
                    request={request}
                    oneType={oneType}
                    limits={limits}
                    error={(field, params) => {
                      const at = `lines[${index}].${field.replace('!', '')}`;
                      // A checklist item or an asked field is named by its own place: `lines[0].checklist[2]`.
                      const inside = field.endsWith('!') ? undefined : Object.entries(errors).find(([key]) => key.startsWith(`${at}[`))?.[1];
                      return message(errors[at] ?? inside, params);
                    }}
                    onChange={(change) => onChange((all) => all.map((other) => (other.key === line.key ? change(other) : other)))}
                  />
                ) : (
                  <div className="text-sm">
                    <StepText lines={steps} index={index} lookups={lookups} request={request} opens={!limits?.noPath} />
                    {errorsAt(index, errors) ? <p className="mt-2 text-xs font-medium text-danger-fg">{t('rule.form.step_incomplete')}</p> : null}
                  </div>
                )}
                {lines.length < LINES_MAX && !limits?.noPath ? (
                  <Button type="button" size="sm" variant="ghost" className="self-start" aria-label={t('rule.form.add_after_named', { n })} onClick={() => onAdd(line.key)}>
                    <PlusIcon aria-hidden="true" />
                    {t('rule.form.add_after')}
                  </Button>
                ) : null}
              </div>
            </li>
          );
        })}
      </ol>
      {lines.length < LINES_MAX ? (
        <div>
          <Button type="button" variant="outline" onClick={() => onAdd(null)}>
            <PlusIcon aria-hidden="true" />
            {t('rule.form.add_step')}
          </Button>
        </div>
      ) : null}
    </>
  );
}
