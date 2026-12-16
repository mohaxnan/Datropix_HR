import { Trash2Icon } from 'lucide-react';
import { useEffect, useState } from 'react';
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
import { ASSIGNEE_KINDS, CHECKLIST_MAX, DETAILS_MAX, DUE_MAX, type LineDraft, type TaskAssigneeKind, withTemplate } from './ruleModel';
import { type RuleLookups, useRuleText } from './useRuleLookups';

/** The server lists at most this many people at once; beyond it they are found by name. */
const PEOPLE_PAGE = 50;

const asMember = (person: TaskMember): Member => ({
  membership_id: person.membership_id,
  user_id: person.membership_id,
  employee: person.employee,
  roles: [],
  status: 'ACTIVE',
  created_at: '',
});

/** The person of a step: whom the caller may give a task to, found by name when the list is long. */
function PersonField({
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

/** One step: what · for whom · by when. Its order of fields leaves room for «opens after» and a result (T-0199). */
export function LineFields({
  line,
  index,
  removable,
  lookups,
  error,
  onChange,
  onRemove,
}: {
  line: LineDraft;
  index: number;
  removable: boolean;
  lookups: RuleLookups;
  error: (field: string, params?: Record<string, unknown>) => string | undefined;
  onChange: (change: (line: LineDraft) => LineDraft) => void;
  onRemove: () => void;
}) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const text = useRuleText(lookups);
  const patch = (values: Partial<LineDraft>) => onChange((prev) => ({ ...prev, ...values }));
  const templates = (lookups.templates ?? []).filter((item) => !item.archived_at || item.id === line.templateId);
  const template = templates.find((item) => item.id === line.templateId);
  return (
    <div role="group" aria-label={t('rule.form.step', { n: index + 1 })} className="flex min-w-0 flex-col gap-4 rounded-card border border-border bg-background p-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{t('rule.form.step', { n: index + 1 })}</h3>
        {removable ? (
          <Button type="button" size="sm" variant="ghost" aria-label={t('rule.form.remove_step', { n: index + 1 })} onClick={onRemove}>
            <Trash2Icon aria-hidden="true" />
            {t('rule.form.remove')}
          </Button>
        ) : null}
      </div>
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
        <Field label={t('rule.form.who')} hint={t(`rule.who_hint.${line.kind}`)}>
          {(control) => (
            <Select {...control} name={`who-${index}`} value={line.kind} onChange={(event) => patch({ kind: event.target.value as TaskAssigneeKind })}>
              {ASSIGNEE_KINDS.map((kind) => (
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
        <Field label={t('rule.form.days')} hint={t('rule.form.days_hint')} error={error('due.days', { min: 0, max: DUE_MAX })} required>
          {(control) => (
            <Input {...control} name={`days-${index}`} inputMode="numeric" dir="ltr" autoComplete="off" value={line.days} onChange={(event) => patch({ days: event.target.value })} />
          )}
        </Field>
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
      </div>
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
        hint={template && template.checklist.length > 0 ? t('rule.form.checklist_from_template', { count: template.checklist.length }) : t('rule.form.checklist_hint')}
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
  );
}
