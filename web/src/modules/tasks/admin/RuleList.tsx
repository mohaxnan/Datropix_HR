import { CircleCheckIcon, CircleMinusIcon, ClockIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useId } from 'react';
import { Button } from '@/components/ui/button';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { PriorityText } from '../tasksUi';
import { useTasksTranslation } from '../useTasksTranslation';
import { type TaskEventDef, type TaskRule, isAvailable, isSkippedLine } from './ruleModel';
import { type RuleLookups, useRuleText } from './useRuleLookups';

/**
 * Rules as sentences: when · if · then the numbered steps (whom, by when). A rule whose event the server
 * does not raise yet says so and cannot be switched on.
 */
export function RuleList({
  rules,
  events,
  lookups,
  headingLevel,
  savingId,
  typeCode,
  onEdit,
  onToggle,
}: {
  rules: readonly TaskRule[];
  events: readonly TaskEventDef[];
  lookups: RuleLookups;
  headingLevel: 2 | 3 | 4;
  savingId: string | null;
  /** Shown inside this request type: its own name is left out, a rule shared with others is marked. */
  typeCode?: string;
  onEdit: (rule: TaskRule) => void;
  onToggle: (rule: TaskRule) => void;
}) {
  return (
    <ul className="flex flex-col gap-3">
      {rules.map((rule) => (
        <li key={rule.id}>
          <RuleCard
            rule={rule}
            available={isAvailable(rule, events)}
            lookups={lookups}
            headingLevel={headingLevel}
            saving={savingId === rule.id}
            typeCode={typeCode}
            onEdit={() => onEdit(rule)}
            onToggle={() => onToggle(rule)}
          />
        </li>
      ))}
    </ul>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 sm:flex-row sm:gap-3">
      <dt className="shrink-0 text-sm font-medium text-muted-foreground sm:w-24">{label}</dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  );
}

function RuleCard({
  rule,
  available,
  lookups,
  headingLevel,
  saving,
  typeCode,
  onEdit,
  onToggle,
}: {
  rule: TaskRule;
  available: boolean;
  lookups: RuleLookups;
  headingLevel: 2 | 3 | 4;
  saving: boolean;
  typeCode?: string;
  onEdit: () => void;
  onToggle: () => void;
}) {
  const { t, i18n } = useTasksTranslation();
  const pick = usePick();
  const text = useRuleText(lookups);
  const headingId = useId();
  const Heading = `h${headingLevel}` as 'h2' | 'h3' | 'h4';
  const name = pick(rule.name_ar, rule.name_en);
  const codes = rule.condition?.request_type_codes ?? [];
  const conditions = text.conditions(rule);
  const known = i18n.exists(`rule.event.${rule.event_code}`, { ns: 'tasks' });
  return (
    <article aria-labelledby={headingId} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Heading id={headingId} className="font-semibold break-words">
            {name}
          </Heading>
          {!available ? (
            <Badge tone="muted" icon={ClockIcon}>
              {t('rule.state.later')}
            </Badge>
          ) : rule.enabled ? (
            <Badge tone="success" icon={CircleCheckIcon}>
              {t('rule.state.on')}
            </Badge>
          ) : (
            <Badge tone="muted" icon={CircleMinusIcon}>
              {t('rule.state.off')}
            </Badge>
          )}
          {typeCode && codes.length !== 1 ? (
            <span className="text-xs text-muted-foreground">{codes.length === 0 ? t('rule.shared_all') : t('rule.shared_some')}</span>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" size="sm" variant="outline" aria-label={t('rule.edit_named', { name })} onClick={onEdit}>
            <PencilIcon aria-hidden="true" />
            {t('rule.edit')}
          </Button>
          {available || rule.enabled ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={saving}
              aria-label={t(rule.enabled ? 'rule.turn_off_named' : 'rule.turn_on_named', { name })}
              onClick={onToggle}
            >
              {saving ? t('common.saving') : t(rule.enabled ? 'rule.turn_off' : 'rule.turn_on')}
            </Button>
          ) : null}
        </div>
      </div>
      {!available ? <p className="text-sm text-muted-foreground">{t('rule.later_note')}</p> : null}
      <dl className="flex flex-col gap-2">
        <Row label={t('rule.when')}>{known ? t(`rule.event.${rule.event_code}`) : t('rule.event_unknown')}</Row>
        <Row label={t('rule.if_label')}>
          {conditions.length > 0 ? (
            <ul className="flex flex-col gap-1">
              {conditions.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          ) : (
            t('rule.if.none')
          )}
        </Row>
        <Row label={t('rule.then')}>
          <ol className="flex flex-col gap-2">
            {rule.lines.map((line, index) => (
              <li key={index} className="flex gap-2">
                {rule.lines.length > 1 ? <span className="tabular-nums text-muted-foreground">{index + 1}.</span> : null}
                <span className="flex min-w-0 flex-col gap-0.5">
                  <span className="font-medium">{text.title(line)}</span>
                  <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground">
                    <span>{t('rule.for', { who: text.assignee(line) })}</span>
                    <span>{line.due.days > 0 ? t('rule.due_in', { count: line.due.days }) : t('rule.due_same_day')}</span>
                    {line.priority ? <PriorityText priority={line.priority} /> : null}
                  </span>
                  {isSkippedLine(line) ? <span className="text-muted-foreground">{t('rule.step_skipped')}</span> : null}
                </span>
              </li>
            ))}
          </ol>
        </Row>
      </dl>
    </article>
  );
}
