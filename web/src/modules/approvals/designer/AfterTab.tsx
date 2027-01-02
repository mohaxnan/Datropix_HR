import { XIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PathTasksNote } from '@/modules/tasks/company/PathTasksNote';
import { TypeRules } from '@/modules/tasks/admin/TypeRules';
import { approvalsApi } from '../approvalsApi';
import { type AfterApproval, subjectTold } from '../approvalsTypes';
import { useMemberLabel, usePick } from '../approvalsUi';
import { MemberField, useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import type { DesignerContext } from './RequestTypeDesigner';

const MAX_ROLES = 10;
const MAX_PEOPLE = 20;

type Values = Required<{ [K in keyof AfterApproval]-?: NonNullable<AfterApproval[K]> }>;

function valuesOf(after: AfterApproval | null | undefined): Values {
  return {
    notify_subject_on_approve: after?.notify_subject_on_approve ?? true,
    notify_manager_on_approve: !!after?.notify_manager_on_approve,
    notify_role_codes: [...(after?.notify_role_codes ?? [])],
    notify_membership_ids: [...(after?.notify_membership_ids ?? [])],
    notify_subject_on_reject: after?.notify_subject_on_reject ?? true,
  };
}

/**
 * Tab «بعد الاعتماد» (spec 10 §3.5): the tasks a final approval opens (T-0148 W2, saved on their own), and
 * who is told on final approval and on rejection. The requester always is; the employee concerned unless
 * it is switched off here, or the type is one he must not know of. Notices carry the type and the
 * request number only, never answers.
 */
export function AfterTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const member = useMemberLabel();
  const { members, roles } = useDirectory();
  const { type, setDirty, reloadType, notify } = context;
  const [values, setValues] = useState<Values>(() => valuesOf(type.after_approval));
  const [saved, setSaved] = useState<Values>(() => valuesOf(type.after_approval));
  const [person, setPerson] = useState('');
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const told = subjectTold(type);
  const isDirty = JSON.stringify(values) !== JSON.stringify(saved);

  useEffect(() => setDirty('after', isDirty), [isDirty, setDirty]);

  const set = <K extends keyof Values>(key: K, value: Values[K]) => setValues((prev) => ({ ...prev, [key]: value }));
  const personName = (id: string) => {
    const found = (members ?? []).find((candidate) => candidate.membership_id === id);
    return member(id, found?.employee ?? null);
  };

  async function save() {
    setFailure(null);
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.saveAfterApproval(client, type.id, values));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const next = valuesOf(outcome.data.after_approval);
    setValues(next);
    setSaved(next);
    notify(t('rd.after.saved'));
    reloadType();
  }

  const box = (label: string, checked: boolean, onChange?: (checked: boolean) => void) => (
    <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="checkbox" className="size-4 accent-primary" checked={checked} disabled={!onChange} onChange={(e) => onChange?.(e.target.checked)} />
      {label}
    </label>
  );

  return (
    <div className="flex max-w-3xl flex-col gap-5">
      <TypeRules type={type} />
      <PathTasksNote typeId={type.id} />
      {told ? null : <InlineMessage tone="info">{t('chains.after.subjectNotTold')}</InlineMessage>}
      <fieldset className="flex flex-col gap-1 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('rd.after.notify_approved')}</legend>
        {box(t('rd.after.requester_always'), true)}
        {told ? box(t('rd.after.subject'), values.notify_subject_on_approve, (v) => set('notify_subject_on_approve', v)) : null}
        {box(t(told ? 'rd.after.manager' : 'chains.after.to.manager'), values.notify_manager_on_approve, (v) => set('notify_manager_on_approve', v))}
        <fieldset className="mt-2 flex flex-col gap-1">
          <legend className="text-sm font-medium">{t('rd.after.role')}</legend>
          {roles === undefined ? <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p> : null}
          {roles === null ? <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p> : null}
          {(roles ?? []).map((role) => (
            <label key={role.code} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="size-4 accent-primary"
                checked={values.notify_role_codes.includes(role.code)}
                disabled={!values.notify_role_codes.includes(role.code) && values.notify_role_codes.length >= MAX_ROLES}
                onChange={(e) =>
                  set('notify_role_codes', e.target.checked ? [...values.notify_role_codes, role.code] : values.notify_role_codes.filter((c) => c !== role.code))
                }
              />
              {pick(role.name_ar, role.name_en)}
            </label>
          ))}
        </fieldset>
        <fieldset className="mt-2 flex flex-col gap-2">
          <legend className="text-sm font-medium">{t('rd.after.people')}</legend>
          {values.notify_membership_ids.length > 0 ? (
            <ul className="flex flex-wrap gap-2">
              {values.notify_membership_ids.map((id) => (
                <li key={id} className="inline-flex items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
                  {personName(id)}
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    aria-label={t('rd.audience.remove_person', { name: personName(id) })}
                    onClick={() => set('notify_membership_ids', values.notify_membership_ids.filter((value) => value !== id))}
                  >
                    <XIcon aria-hidden="true" />
                  </Button>
                </li>
              ))}
            </ul>
          ) : null}
          {values.notify_membership_ids.length < MAX_PEOPLE ? (
            <div className="flex flex-wrap items-end gap-2">
              <MemberField name="notify_person" label={t('rd.audience.pick_person')} value={person} onChange={setPerson} members={members} allowEmpty />
              <Button
                type="button"
                variant="outline"
                disabled={!person || values.notify_membership_ids.includes(person)}
                onClick={() => {
                  set('notify_membership_ids', [...values.notify_membership_ids, person.trim().toLowerCase()]);
                  setPerson('');
                }}
              >
                {t('rd.after.add_person')}
              </Button>
            </div>
          ) : null}
        </fieldset>
      </fieldset>

      <fieldset className="flex flex-col gap-1 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('rd.after.notify_rejected')}</legend>
        {box(t('rd.after.requester_always'), true)}
        {told ? box(t('rd.after.subject'), values.notify_subject_on_reject, (v) => set('notify_subject_on_reject', v)) : null}
      </fieldset>

      <p className="text-xs text-muted-foreground">{t('rd.after.privacy')}</p>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="button" disabled={saving || !isDirty} onClick={() => void save()}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
        {isDirty ? (
          <Button type="button" variant="outline" disabled={saving} onClick={() => setValues(saved)}>
            {t('rd.undo_edits')}
          </Button>
        ) : null}
      </div>
    </div>
  );
}
