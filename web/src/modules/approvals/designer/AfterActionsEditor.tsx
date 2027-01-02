import { PlusIcon, Trash2Icon, XIcon } from 'lucide-react';
import { type ReactNode, useId } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { ACTION_KINDS, type ActionErrors, type ActionValues, MAX_ACTIONS, MAX_ACTION_PEOPLE, MAX_ACTION_ROLES, newAction } from '../afterActions';
import { isUuid } from '../approvalsForms';
import type { AfterAction, AfterActionKind, Chain, Member, RoleView } from '../approvalsTypes';
import { useMemberLabel, usePick, useRoleName } from '../approvalsUi';
import { type Loaded, MemberField } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

/** An action in one line: what it does and who gets it. `told`: see {@link subjectTold}. */
export function useActionLine(roles?: readonly RoleView[] | null, told = true) {
  const { t } = useApprovalsTranslation();
  const member = useMemberLabel();
  const roleName = useRoleName(roles);
  return ({ kind, to, text_ar, text_en }: AfterAction, people: Chain['people']): string => {
    const who = [
      ...(to.requester ? [t('chains.after.to.requester')] : []),
      ...(to.subject && told ? [t('chains.after.to.subject')] : []),
      ...(to.manager ? [t('chains.after.to.manager')] : []),
      ...(to.role_codes ?? []).map((code) => t('actor.roleNamed', { role: roleName(code) })),
      ...(to.membership_ids ?? []).map((id) => member(id, people.find((one) => one.membership_id === id)?.person)),
    ].join(t('fact.separator'));
    if (!who) return t('chains.after.lineNobody', { kind: t(`chains.after.kind.${kind}`) });
    return t(text_ar || text_en ? 'chains.after.lineWithText' : 'chains.after.line', { kind: t(`chains.after.kind.${kind}`), who });
  };
}

/** What the system does by itself once a request on this path is approved: an optional, ordered list. */
export function AfterActionsEditor({
  actions,
  errors,
  people,
  members,
  roles,
  told = true,
  onChange,
}: {
  actions: readonly ActionValues[];
  errors: readonly ActionErrors[];
  /** Whom the stored path names. */
  people: Chain['people'];
  members: Loaded<Member>;
  roles: Loaded<RoleView>;
  /** False: a type the employee concerned must not know of, so he is not offered. */
  told?: boolean;
  /** `removed`: the place of an action taken out, so its errors go with it. */
  onChange: (actions: ActionValues[], removed?: number) => void;
}) {
  const { t } = useApprovalsTranslation();
  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{t('chains.after.title')}</legend>
      <p className="text-sm text-muted-foreground">{t('chains.after.intro')}</p>
      {told ? null : <InlineMessage tone="info">{t('chains.after.subjectNotTold')}</InlineMessage>}
      {actions.length === 0 ? <p className="text-sm">{t('chains.after.empty')}</p> : null}
      <ol className="flex flex-col gap-3">
        {actions.map((action, index) => (
          <li key={index}>
            <ActionEditor
              n={index + 1}
              action={action}
              errors={errors[index]}
              people={people}
              members={members}
              roles={roles}
              told={told}
              onChange={(patch) => onChange(actions.map((one, i) => (i === index ? { ...one, ...patch } : one)))}
              onRemove={() => onChange(actions.filter((_, i) => i !== index), index)}
            />
          </li>
        ))}
      </ol>
      {actions.length < MAX_ACTIONS ? (
        <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => onChange([...actions, newAction()])}>
          <PlusIcon aria-hidden="true" />
          {t('chains.after.add')}
        </Button>
      ) : (
        <p className="text-xs text-muted-foreground">{t('chains.after.full', { max: MAX_ACTIONS })}</p>
      )}
    </fieldset>
  );
}

function ActionEditor({
  n,
  action,
  errors,
  people,
  members,
  roles,
  told,
  onChange,
  onRemove,
}: {
  n: number;
  action: ActionValues;
  errors?: ActionErrors;
  people: Chain['people'];
  members: Loaded<Member>;
  roles: Loaded<RoleView>;
  told: boolean;
  onChange: (patch: Partial<ActionValues>) => void;
  onRemove: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const roleName = useRoleName(roles);
  const member = useMemberLabel();
  const errorId = useId();
  const error = (field: keyof ActionErrors) => (errors?.[field] ? t(errors[field]!) : undefined);
  const known = (id: string) => people.find((one) => one.membership_id === id);
  const personName = (id: string) => member(id, members?.find((one) => one.membership_id === id)?.employee ?? known(id)?.person);
  const left = action.membership_ids.filter((id) => known(id)?.active === false);

  const box = (key: 'requester' | 'subject' | 'manager', first = false) => (
    <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input
        type="checkbox"
        className="size-4 accent-primary"
        checked={action[key]}
        aria-invalid={first && errors?.to ? true : undefined}
        aria-describedby={first && errors?.to ? errorId : undefined}
        onChange={(event) => onChange({ [key]: event.target.checked })}
      />
      {t(`chains.after.to.${key}`)}
    </label>
  );

  return (
    <fieldset className="flex flex-col gap-3 rounded-input border border-border p-3">
      <legend className="px-1 text-sm font-medium">{t('chains.after.action', { n })}</legend>
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <Field label={t('chains.after.what')} required hint={action.kind ? t(`chains.after.hint.${action.kind}`) : undefined} error={error('kind')}>
            {(control) => (
              <Select {...control} name={`action-kind-${n}`} value={action.kind} onChange={(event) => onChange({ kind: event.target.value as AfterActionKind | '' })}>
                <option value="">{t('chains.after.pick')}</option>
                {ACTION_KINDS.map((kind) => (
                  <option key={kind} value={kind}>
                    {t(`chains.after.kind.${kind}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        <Button type="button" variant="ghost" size="icon" aria-label={t('chains.after.remove', { n })} onClick={onRemove}>
          <Trash2Icon aria-hidden="true" />
        </Button>
      </div>
      <fieldset className="flex flex-col gap-1">
        <legend className="text-sm font-medium">{t('chains.after.who')}</legend>
        {box('requester', true)}
        {told ? box('subject') : null}
        {box('manager')}
        {errors?.to ? (
          <p id={errorId} className="text-xs font-medium text-danger-fg" role="alert">
            {error('to')}
          </p>
        ) : null}
      </fieldset>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-2">
          <Field label={t('chains.after.role')} hint={roles === null ? t('rd.audience.list_failed') : t('chains.after.roleHint')}>
            {(control) => (
              <Select
                {...control}
                name={`action-role-${n}`}
                value=""
                disabled={!roles || action.role_codes.length >= MAX_ACTION_ROLES}
                onChange={(event) => (event.target.value ? onChange({ role_codes: [...action.role_codes, event.target.value] }) : undefined)}
              >
                <option value="">{t('chains.after.addRole')}</option>
                {(roles ?? [])
                  .filter((role) => !action.role_codes.includes(role.code))
                  .map((role) => (
                    <option key={role.code} value={role.code}>
                      {pick(role.name_ar, role.name_en)}
                    </option>
                  ))}
              </Select>
            )}
          </Field>
          <Chosen label={t('chains.after.role')}>
            {action.role_codes.map((code) => (
              <Chip key={code} name={roleName(code)} onRemove={() => onChange({ role_codes: action.role_codes.filter((one) => one !== code) })} />
            ))}
          </Chosen>
        </div>
        <div className="flex flex-col gap-2">
          {action.membership_ids.length < MAX_ACTION_PEOPLE ? (
            <MemberField
              name={`action-person-${n}`}
              label={t('chains.after.people')}
              value=""
              members={members?.filter((one) => !action.membership_ids.includes(one.membership_id)) ?? members}
              onChange={(value) => {
                const id = value.trim().toLowerCase();
                if (isUuid(id) && !action.membership_ids.includes(id)) onChange({ membership_ids: [...action.membership_ids, id] });
              }}
            />
          ) : (
            <p className="text-sm">{t('chains.after.peopleFull', { max: MAX_ACTION_PEOPLE })}</p>
          )}
          <Chosen label={t('chains.after.people')}>
            {action.membership_ids.map((id) => (
              <Chip key={id} name={personName(id)} onRemove={() => onChange({ membership_ids: action.membership_ids.filter((one) => one !== id) })} />
            ))}
          </Chosen>
        </div>
      </div>
      {left.map((id) => (
        <InlineMessage key={id} tone="warning">
          {t('chains.after.left', { name: personName(id) })}
        </InlineMessage>
      ))}
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        {(['text_ar', 'text_en'] as const).map((key) => (
          <Field key={key} label={t(`chains.after.${key}`)} error={error(key)}>
            {(control) => (
              <textarea {...control} name={`action-${key}-${n}`} rows={3} className={textareaClasses} dir={key === 'text_ar' ? 'rtl' : 'ltr'} value={action[key]} onChange={(event) => onChange({ [key]: event.target.value })} />
            )}
          </Field>
        ))}
      </div>
      <p className="text-xs text-muted-foreground">{t('chains.after.textHint')}</p>
    </fieldset>
  );
}

function Chosen({ label, children }: { label: string; children: ReactNode[] }) {
  return children.length > 0 ? (
    <ul aria-label={label} className="flex flex-wrap gap-2">
      {children}
    </ul>
  ) : null;
}

function Chip({ name, onRemove }: { name: string; onRemove: () => void }) {
  const { t } = useApprovalsTranslation();
  return (
    <li className="inline-flex items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
      {name}
      <Button type="button" size="icon" variant="ghost" aria-label={t('rd.audience.remove_person', { name })} onClick={onRemove}>
        <XIcon aria-hidden="true" />
      </Button>
    </li>
  );
}
