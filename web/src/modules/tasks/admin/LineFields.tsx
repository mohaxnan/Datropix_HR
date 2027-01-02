import { PlusIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import type { Member } from '@/modules/approvals/approvalsTypes';
import { usePick } from '@/modules/approvals/approvalsUi';
import { type Loaded, MemberField } from '@/modules/approvals/pickers';
import { tasksApi } from '../tasksApi';
import { TASK_PRIORITIES, type TaskMember, type TaskPriority } from '../tasksTypes';
import { useTasksTranslation } from '../useTasksTranslation';
import { ConditionFields } from './ConditionFields';
import { ResultFields } from './ResultFields';
import { type RequestSources, askable } from './conditionSources';
import {
  ASSIGNEE_KINDS,
  CHECKLIST_MAX,
  DETAILS_MAX,
  DUE_MAX,
  type LineDraft,
  RESULT_TO_MAX,
  type ReceiverDraft,
  type TaskAssigneeKind,
  asksOf,
  withTemplate,
} from './ruleModel';
import { type RuleLookups, useRuleText } from './useRuleLookups';

/** The server lists at most this many people at once; beyond it they are found by name. */
const PEOPLE_PAGE = 50;

export const asMember = (person: TaskMember): Member => ({
  membership_id: person.membership_id,
  user_id: person.membership_id,
  employee: person.employee,
  roles: [],
  status: 'ACTIVE',
  created_at: '',
});

/** The person of a step: whom the caller may give a task to, found by name when the list is long. */
export function PersonField({
  value,
  onChange,
  members,
  error,
  name,
}: {
  value: string;
  onChange: (id: string) => void;
  members: Loaded<Member>;
  error?: string;
  name: string;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const [text, setText] = useState('');
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<Member | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setQuery(text.trim().slice(0, 100)), 300);
    return () => clearTimeout(timer);
  }, [text]);
  const found = useApiLoad(async () => (query ? tasksApi.assignees(client, query) : { data: { people: [], roles: [] }, response: new Response() }), [client, query]);

  let options: Loaded<Member> = members;
  if (query) {
    options = found.state.status === 'loading' ? undefined : found.state.status === 'ready' ? found.state.data.people.map(asMember) : null;
  }
  // The person already picked keeps his name while the list is narrowed.
  if (options && chosen?.membership_id === value && !options.some((member) => member.membership_id === value)) options = [chosen, ...options];

  return (
    <div className="flex flex-col gap-3">
      {(members?.length ?? 0) >= PEOPLE_PAGE ? (
        <Field label={t('rule.form.find_person')} hint={t('rule.form.find_person_hint')}>
          {(control) => <Input {...control} type="search" autoComplete="off" value={text} onChange={(event) => setText(event.target.value)} />}
        </Field>
      ) : null}
      <MemberField
        name={name}
        label={t('rule.form.person')}
        value={value}
        onChange={(id) => {
          setChosen((options ?? []).find((member) => member.membership_id === id) ?? null);
          onChange(id);
        }}
        members={options}
        error={error}
        required
      />
    </div>
  );
}

export function RoleField({
  label,
  emptyLabel,
  value,
  onChange,
  directory,
  error,
  required,
  name,
}: {
  label: string;
  emptyLabel: string;
  value: string;
  onChange: (id: string) => void;
  directory: RuleLookups['directory'];
  error?: string;
  required?: boolean;
  name: string;
}) {
  const { t } = useTasksTranslation();
  const { roles } = directory;
  // Role pools need their own permission: without it the server's list is empty, not refused.
  const none = roles === null || roles?.length === 0;
  return (
    <Field label={label} error={error} required={required} hint={none ? t('rule.form.no_roles') : undefined}>
      {(control) => (
        <Select {...control} name={name} value={value} disabled={roles === undefined} onChange={(event) => onChange(event.target.value)}>
          <option value="">{emptyLabel}</option>
          {(roles ?? []).map((role) => (
            <option key={role.id} value={role.id}>
              {directory.roleName(role)}
            </option>
          ))}
          {value && !(roles ?? []).some((role) => role.id === value) ? <option value={value}>{t('rule.who.role_unnamed')}</option> : null}
        </Select>
      )}
    </Field>
  );
}

function Part({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col gap-3 border-t border-border pt-4">
      <div>
        <h4 id={id} className="text-sm font-semibold">
          {title}
        </h4>
        {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
      </div>
      {children}
    </section>
  );
}

/** People who are named by their part in the request, not by name. */
const TOLD_KINDS = ['SUBJECT', 'SUBJECT_MANAGER', 'REQUESTER', 'LAST_APPROVER'] as const satisfies readonly TaskAssigneeKind[];

/** Who is told when the task is done, and may then read its result. */
function Receivers({
  value,
  onChange,
  lookups,
  error,
  id,
}: {
  value: readonly ReceiverDraft[];
  onChange: (next: ReceiverDraft[]) => void;
  lookups: RuleLookups;
  error: (field: string) => string | undefined;
  id: number;
}) {
  const { t } = useTasksTranslation();
  const set = (at: number, patch: Partial<ReceiverDraft>) => onChange(value.map((who, n) => (n === at ? { ...who, ...patch } : who)));
  const full = value.length >= RESULT_TO_MAX;
  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-1 gap-x-4 sm:grid-cols-2">
        {TOLD_KINDS.map((kind) => {
          const checked = value.some((who) => who.kind === kind);
          return (
            <label key={kind} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="size-4 shrink-0 accent-primary"
                checked={checked}
                disabled={!checked && full}
                onChange={() => onChange(checked ? value.filter((who) => who.kind !== kind) : [...value, { kind, membershipId: '', roleId: '' }])}
              />
              {t(`rule.who.${kind}`)}
            </label>
          );
        })}
      </div>
      {value.map((who, at) =>
        who.kind === 'ROLE' || who.kind === 'PERSON' ? (
          <div key={at} className="flex items-start gap-2">
            <div className="min-w-0 flex-1">
              {who.kind === 'ROLE' ? (
                <RoleField
                  label={t('rule.told.role')}
                  emptyLabel={t('new.pick_role')}
                  value={who.roleId}
                  onChange={(roleId) => set(at, { roleId })}
                  directory={lookups.directory}
                  error={error(`result_to[${at}].role_id`)}
                  required
                  name={`told-role-${id}-${at}`}
                />
              ) : (
                <PersonField
                  name={`told-person-${id}-${at}`}
                  value={who.membershipId}
                  onChange={(membershipId) => set(at, { membershipId })}
                  members={lookups.directory.members}
                  error={error(`result_to[${at}].membership_id`)}
                />
              )}
            </div>
            <Button type="button" size="icon" variant="ghost" aria-label={t('rule.told.remove')} onClick={() => onChange(value.filter((_, n) => n !== at))}>
              <Trash2Icon aria-hidden="true" />
            </Button>
          </div>
        ) : null,
      )}
      {full ? null : (
        <div className="flex flex-wrap gap-2">
          {(['ROLE', 'PERSON'] as const).map((kind) => (
            <Button key={kind} type="button" size="sm" variant="outline" onClick={() => onChange([...value, { kind, membershipId: '', roleId: '' }])}>
              <PlusIcon aria-hidden="true" />
              {t(`rule.told.add_${kind}`)}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}

/** What a kind of rule may not carry: the fields are left out instead of offered and refused (exit plans, T-0258). */
export interface LineLimits {
  /** The assignee kinds offered; a stored kind outside them stays visible so it can be changed. */
  kinds?: readonly TaskAssigneeKind[];
  /** No «opens after» and no condition: every step opens with the event. */
  noPath?: boolean;
  /** Nobody is told the result. */
  noReceivers?: boolean;
  /** Replaces the hint of the due days. */
  daysHint?: string;
}

/** One step: what, for whom, by when · when it opens · what it asks for · who is told. */
export function LineFields({
  line,
  lines,
  index,
  lookups,
  request,
  oneType,
  limits,
  error,
  onChange,
}: {
  line: LineDraft;
  lines: readonly LineDraft[];
  index: number;
  lookups: RuleLookups;
  request: RequestSources;
  /** The rule is for one kind of request, so its data can be asked about. */
  oneType: boolean;
  limits?: LineLimits;
  /** `condition!` = about the condition as a whole, not about one of its rows. */
  error: (field: string, params?: Record<string, unknown>) => string | undefined;
  onChange: (change: (line: LineDraft) => LineDraft) => void;
}) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const text = useRuleText(lookups);
  const patch = (values: Partial<LineDraft>) => onChange((prev) => ({ ...prev, ...values }));
  const templates = (lookups.templates ?? []).filter((item) => !item.archived_at || item.id === line.templateId);
  const template = templates.find((item) => item.id === line.templateId);
  const titleOf = (other: LineDraft) => {
    const own = other.title.trim() || (lookups.templates ?? []).find((item) => item.id === other.templateId)?.title_pattern;
    return own ? text.titleText(own) : t('rule.form.untitled');
  };
  const parent = lines.find((other) => other.key === line.after);
  const asks = asksOf(line, lookups.templates);
  const answers = parent ? askable(asksOf(parent, lookups.templates), 'result') : [];
  const [more, setMore] = useState(() => !!(line.priority || line.details || line.checklist));
  const wholeCondition = error('condition!');
  const offered = limits?.kinds ?? ASSIGNEE_KINDS;
  const kinds = offered.includes(line.kind) ? offered : [...offered, line.kind];
  return (
    <div className="flex min-w-0 flex-col gap-4">
      {templates.length > 0 || line.templateId ? (
        <Field label={t('rule.form.template')} hint={t('rule.form.template_hint')} error={error('template_id')}>
          {(control) => (
            <Select
              {...control}
              name={`template-${index}`}
              value={line.templateId}
              onChange={(event) => onChange((prev) => withTemplate(prev, templates.find((item) => item.id === event.target.value) ?? null))}
            >
              <option value="">{t('new.no_template')}</option>
              {templates.map((item) => (
                <option key={item.id} value={item.id}>
                  {pick(item.name_ar, item.name_en)}
                </option>
              ))}
              {line.templateId && !template ? <option value={line.templateId}>{t('rule.step_template')}</option> : null}
            </Select>
          )}
        </Field>
      ) : null}
      <Field
        label={t('rule.form.title')}
        hint={template ? t('rule.form.title_from_template', { title: text.titleText(template.title_pattern) }) : t('rule.form.title_hint', { token: '{employee}' })}
        error={error('title')}
        required={!line.templateId}
      >
        {(control) => <Input {...control} name={`title-${index}`} autoComplete="off" value={line.title} onChange={(event) => patch({ title: event.target.value })} />}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('rule.form.who')} hint={t(`rule.who_hint.${line.kind}`)} error={error('assignee.kind')}>
          {(control) => (
            <Select {...control} name={`who-${index}`} value={line.kind} onChange={(event) => patch({ kind: event.target.value as TaskAssigneeKind })}>
              {kinds.map((kind) => (
                <option key={kind} value={kind}>
                  {t(`rule.who.${kind}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {line.kind === 'ROLE' ? (
          <RoleField
            label={t('rule.form.role')}
            emptyLabel={t('new.pick_role')}
            value={line.roleId}
            onChange={(roleId) => patch({ roleId })}
            directory={lookups.directory}
            error={error('assignee.role_id')}
            required
            name={`role-${index}`}
          />
        ) : null}
        {line.kind === 'PERSON' ? (
          <PersonField
            name={`person-${index}`}
            value={line.membershipId}
            onChange={(membershipId) => patch({ membershipId })}
            members={lookups.directory.members}
            error={error('assignee.membership_id')}
          />
        ) : null}
        <Field label={t('rule.form.days')} hint={limits?.daysHint ?? t(line.after === null ? 'rule.form.days_hint' : 'rule.form.days_hint_after')} error={error('due.days', { min: 0, max: DUE_MAX })} required>
          {(control) => (
            <Input {...control} name={`days-${index}`} inputMode="numeric" dir="ltr" autoComplete="off" value={line.days} onChange={(event) => patch({ days: event.target.value })} />
          )}
        </Field>
      </div>
      {limits?.noPath ? null : (
        <Part title={t('rule.form.opens')}>
          {index > 0 ? (
            <Field label={t('rule.form.opens_when')} error={error('after.line')}>
              {(control) => (
                <Select
                  {...control}
                  name={`after-${index}`}
                  value={line.after ?? ''}
                  onChange={(event) => patch({ after: event.target.value ? Number(event.target.value) : null })}
                >
                  <option value="">{t('rule.path.at_event')}</option>
                  {lines.slice(0, index).map((other, at) => (
                    <option key={other.key} value={other.key}>
                      {t('rule.form.after_step', { n: at + 1, title: titleOf(other) })}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : (
            <p className="text-sm">{t('rule.path.at_event')}</p>
          )}
          {line.condition.kind === 'simple' && line.condition.rows.length === 0 ? <p className="text-sm text-muted-foreground">{t('rule.cond.none')}</p> : null}
          <ConditionFields
            model={line.condition}
            sources={[...answers, ...request.sources]}
            loading={request.loading}
            id={index + 1}
            error={(path) => error(`condition.${path}`)}
            onChange={(condition) => patch({ condition })}
          />
          {wholeCondition ? <p className="text-xs font-medium text-danger-fg">{wholeCondition}</p> : null}
          {request.failed ? <p className="text-xs text-muted-foreground">{t('rule.cond.failed')}</p> : null}
          {!oneType ? <p className="text-xs text-muted-foreground">{t('rule.cond.one_type')}</p> : null}
          {parent && answers.length === 0 ? <p className="text-xs text-muted-foreground">{t('rule.cond.no_answers')}</p> : null}
        </Part>
      )}
      <Part title={t('rule.asks.title')} hint={t('rule.asks.hint')}>
        {line.resultFields.length === 0 && asks.length > 0 ? (
          <p className="text-sm">{t('rule.asks.from_template', { fields: asks.map((field) => pick(field.label_ar, field.label_en)).join(t('rule.separator')) })}</p>
        ) : null}
        <ResultFields
          fields={line.resultFields}
          usedIn={(key) => lines.filter((other) => other.after === line.key && JSON.stringify(other.condition).includes(`"result.${key}"`)).map(titleOf)}
          error={error('result_fields')}
          onChange={(resultFields) => patch({ resultFields })}
        />
      </Part>
      {limits?.noReceivers ? null : (
        <Part title={t('rule.told.title')} hint={t('rule.told.hint')}>
          <Receivers value={line.resultTo} onChange={(resultTo) => patch({ resultTo })} lookups={lookups} error={error} id={index} />
        </Part>
      )}
      <details
        open={more || !!error('details') || !!error('checklist')}
        onToggle={(event) => setMore(event.currentTarget.open)}
        className="border-t border-border pt-4"
      >
        <summary className="cursor-pointer text-sm font-semibold">{t('rule.form.more')}</summary>
        <div className="mt-3 flex flex-col gap-4">
          <Field label={t('new.priority')}>
            {(control) => (
              <Select {...control} name={`priority-${index}`} value={line.priority} onChange={(event) => patch({ priority: event.target.value as TaskPriority | '' })}>
                <option value="">{line.templateId ? t('rule.form.priority_template') : t('rule.form.priority_default')}</option>
                {TASK_PRIORITIES.map((priority) => (
                  <option key={priority} value={priority}>
                    {t(`priority.${priority}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('new.details')} hint={template?.details ? t('rule.form.details_from_template') : undefined} error={error('details', { max: DETAILS_MAX })}>
            {(control) => (
              <textarea
                {...control}
                name={`details-${index}`}
                rows={2}
                className={cn(controlClasses, 'h-auto py-2')}
                value={line.details}
                onChange={(event) => patch({ details: event.target.value })}
              />
            )}
          </Field>
          <Field
            label={t('new.checklist')}
            hint={template && template.checklist.length > 0 ? t('rule.form.checklist_from_template', { count: template.checklist.length }) : t(asks.length > 0 ? 'rule.form.checklist_hint_asks' : 'rule.form.checklist_hint')}
            error={error('checklist', { max: CHECKLIST_MAX })}
          >
            {(control) => (
              <textarea
                {...control}
                name={`checklist-${index}`}
                rows={3}
                className={cn(controlClasses, 'h-auto py-2')}
                value={line.checklist}
                onChange={(event) => patch({ checklist: event.target.value })}
              />
            )}
          </Field>
        </div>
      </details>
    </div>
  );
}
