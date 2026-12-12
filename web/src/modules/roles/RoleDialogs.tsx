import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { navigate } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { rolesApi } from './rolesApi';
import {
  type DraftChanges,
  OWNER_ROLE,
  type PermissionView,
  ROLE_TEMPLATES,
  type RoleTemplate,
  type RoleView,
  refusalOf,
} from './rolesModel';
import { RefusalMessage, SensitiveMark, usePermissionLabel, useReachLabel, useRoleName } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

const NAME_MAX = 100;
const DESC_MAX = 300;

/** A failure as one clear sentence when the server named a refusal, else the generic save failure. */
export function FailureMessage({ failure }: { failure: ApiFailure }) {
  const refusal = refusalOf(failure);
  return refusal ? <RefusalMessage refusal={refusal} /> : <SaveFailureMessage failure={failure} />;
}

/**
 * Shell of every roles dialog: title, failure, body, Cancel + one named action (never "OK").
 * Closing is blocked while saving. A phone gets the dialog as a bottom sheet (spec 06 §8.5).
 */
export function RolesDialog({
  title,
  description,
  saving,
  failure,
  summary,
  onClose,
  onSubmit,
  submitLabel,
  submitVariant = 'default',
  submitDisabled = false,
  wide = false,
  children,
}: {
  title: string;
  description?: ReactNode;
  saving: boolean;
  failure: ApiFailure | null;
  /** Shown instead of the failure after a failed local check. */
  summary?: string | null;
  onClose: () => void;
  /** Returns true when the form had errors (focus then moves to the first one). */
  onSubmit: () => Promise<boolean> | boolean;
  submitLabel: string | null;
  submitVariant?: 'default' | 'destructive';
  submitDisabled?: boolean;
  wide?: boolean;
  children?: ReactNode;
}) {
  const { t } = useRolesTranslation();
  const formRef = useRef<HTMLFormElement>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const invalid = await onSubmit();
    if (invalid) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('common.close')}
        className={cn('max-sm:mt-auto max-sm:rounded-b-none', wide ? 'max-w-2xl' : undefined)}
      >
        <DialogTitle>{title}</DialogTitle>
        {description ? <DialogDescription>{description}</DialogDescription> : null}
        <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
          {summary ? (
            <InlineMessage tone="danger" role="alert">
              {summary}
            </InlineMessage>
          ) : failure ? (
            <FailureMessage failure={failure} />
          ) : null}
          {children}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            {submitLabel ? (
              <Button type="submit" variant={submitVariant} disabled={saving || submitDisabled}>
                {saving ? t('common.saving') : submitLabel}
              </Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

type Start = 'blank' | 'copy' | 'template';

interface NameValues {
  nameAr: string;
  nameEn: string;
  descAr: string;
  descEn: string;
}

type NameErrors = Partial<Record<keyof NameValues | 'copy' | 'template', string>>;

function checkNames(values: NameValues, namesRequired: boolean): NameErrors {
  const errors: NameErrors = {};
  for (const key of ['nameAr', 'nameEn'] as const) {
    const value = values[key].trim();
    if (namesRequired && !value) errors[key] = 'create.errorRequired';
    else if (value.length > NAME_MAX) errors[key] = 'create.errorTooLong';
  }
  for (const key of ['descAr', 'descEn'] as const) {
    if (values[key].trim().length > DESC_MAX) errors[key] = 'create.errorTooLong';
  }
  return errors;
}

/** Server 400 TAKEN / TOO_LONG on a name field → the field's error. */
function serverNameErrors(failure: ApiFailure): NameErrors {
  const map: Record<string, keyof NameValues> = {
    name_ar: 'nameAr',
    name_en: 'nameEn',
    description_ar: 'descAr',
    description_en: 'descEn',
  };
  const errors: NameErrors = {};
  for (const detail of failure.details) {
    const field = map[detail.field];
    if (!field) continue;
    errors[field] = detail.code === 'TAKEN' ? 'refusal.TAKEN' : detail.code === 'TOO_LONG' ? 'create.errorTooLong' : 'create.errorRequired';
  }
  return errors;
}

function NameFields({
  values,
  errors,
  onChange,
  namesLocked = false,
}: {
  values: NameValues;
  errors: NameErrors;
  onChange: (values: NameValues) => void;
  namesLocked?: boolean;
}) {
  const { t } = useRolesTranslation();
  const set = (key: keyof NameValues) => (event: { target: { value: string } }) => onChange({ ...values, [key]: event.target.value });
  return (
    <>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('create.nameAr')} hint={t('create.nameHint')} error={errors.nameAr ? t(errors.nameAr) : undefined} required={!namesLocked}>
          {(control) => (
            <Input {...control} name="name_ar" dir="rtl" value={values.nameAr} onChange={set('nameAr')} disabled={namesLocked} maxLength={NAME_MAX + 20} />
          )}
        </Field>
        <Field label={t('create.nameEn')} hint={t('create.nameHint')} error={errors.nameEn ? t(errors.nameEn) : undefined} required={!namesLocked}>
          {(control) => (
            <Input {...control} name="name_en" dir="ltr" value={values.nameEn} onChange={set('nameEn')} disabled={namesLocked} maxLength={NAME_MAX + 20} />
          )}
        </Field>
      </div>
      <Field label={t('create.descAr')} hint={t('create.descHint')} error={errors.descAr ? t(errors.descAr) : undefined}>
        {(control) => (
          <textarea {...control} name="description_ar" dir="rtl" rows={2} className={cn(controlClasses, 'h-auto py-2')} value={values.descAr} onChange={set('descAr')} />
        )}
      </Field>
      <Field label={t('create.descEn')} hint={t('create.descHint')} error={errors.descEn ? t(errors.descEn) : undefined}>
        {(control) => (
          <textarea {...control} name="description_en" dir="ltr" rows={2} className={cn(controlClasses, 'h-auto py-2')} value={values.descEn} onChange={set('descEn')} />
        )}
      </Field>
    </>
  );
}

const nullIfEmpty = (value: string) => (value.trim() ? value.trim() : null);

/** «دور جديد» (spec 06 §3): names, description, start from blank / a copy of a role / a starter template. */
export function NewRoleDialog({
  roles,
  copyFrom,
  onClose,
}: {
  roles: readonly RoleView[];
  /** Opened from «نسخ الدور»: the copy is preselected. */
  copyFrom?: RoleView;
  onClose: () => void;
}) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const [values, setValues] = useState<NameValues>({ nameAr: '', nameEn: '', descAr: '', descEn: '' });
  const [start, setStart] = useState<Start>(copyFrom ? 'copy' : 'blank');
  const [copy, setCopy] = useState(copyFrom?.code ?? '');
  const [template, setTemplate] = useState<RoleTemplate | ''>('');
  const [errors, setErrors] = useState<NameErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const copyable = roles.filter((role) => role.code !== OWNER_ROLE);

  async function submit(): Promise<boolean> {
    const found = checkNames(values, true);
    if (start === 'copy' && !copy) found.copy = 'create.errorPickRole';
    if (start === 'template' && !template) found.template = 'create.errorPickTemplate';
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      rolesApi.createRole(client, {
        name_ar: values.nameAr.trim(),
        name_en: values.nameEn.trim(),
        description_ar: nullIfEmpty(values.descAr),
        description_en: nullIfEmpty(values.descEn),
        copy_from_role_code: start === 'copy' ? copy : null,
        template: start === 'template' && template ? template : null,
      }),
    );
    setSaving(false);
    if (!outcome.ok) {
      const fieldErrors = serverNameErrors(outcome.failure);
      setErrors(fieldErrors);
      setFailure(outcome.failure);
      return Object.keys(fieldErrors).length > 0;
    }
    onClose();
    // The new role opens with its tree (spec 06 §3 "After create").
    navigate(`/admin/roles/${encodeURIComponent(outcome.data.code)}`);
    return false;
  }

  const hasLocalErrors = Object.keys(errors).length > 0 && !failure;
  return (
    <RolesDialog
      title={copyFrom ? t('create.copyTitle', { role: roleName(copyFrom) }) : t('create.title')}
      description={t('create.codeNote')}
      saving={saving}
      failure={failure}
      summary={hasLocalErrors ? t('create.summary') : null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('create.submit')}
      wide
    >
      <NameFields values={values} errors={errors} onChange={setValues} />
      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-sm font-medium">{t('create.start')}</legend>
        {(['blank', 'copy', 'template'] as const).map((option) => (
          <label key={option} className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="start" value={option} checked={start === option} onChange={() => setStart(option)} className="size-4 accent-primary" />
            {t(option === 'blank' ? 'create.startBlank' : option === 'copy' ? 'create.startCopy' : 'create.startTemplate')}
          </label>
        ))}
        {start === 'copy' ? (
          <Field label={t('create.copyFrom')} error={errors.copy ? t(errors.copy) : undefined} required>
            {(control) => (
              <Select {...control} name="copy_from" value={copy} onChange={(event) => setCopy(event.target.value)}>
                <option value="">{t('create.copyPick')}</option>
                {copyable.map((role) => (
                  <option key={role.code} value={role.code}>
                    {roleName(role)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        {start === 'template' ? (
          <Field
            label={t('create.template')}
            hint={template ? t(`templates.${template}_hint`) : undefined}
            error={errors.template ? t(errors.template) : undefined}
            required
          >
            {(control) => (
              <Select {...control} name="template" value={template} onChange={(event) => setTemplate(event.target.value as RoleTemplate | '')}>
                <option value="">{t('create.templatePick')}</option>
                {ROLE_TEMPLATES.map((key) => (
                  <option key={key} value={key}>
                    {t(`templates.${key}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
      </fieldset>
    </RolesDialog>
  );
}

/** «تعديل الاسم والوصف»: names of a default role are read-only (400 SYSTEM_ROLE) → only descriptions. */
export function RenameDialog({ role, onClose, onSaved }: { role: RoleView; onClose: () => void; onSaved: (role: RoleView) => void }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<NameValues>({
    nameAr: role.name_ar,
    nameEn: role.name_en,
    descAr: role.description_ar ?? '',
    descEn: role.description_en ?? '',
  });
  const [errors, setErrors] = useState<NameErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    const found = checkNames(values, !role.is_system);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const body = {
      ...(role.is_system ? {} : { name_ar: values.nameAr.trim(), name_en: values.nameEn.trim() }),
      description_ar: nullIfEmpty(values.descAr),
      description_en: nullIfEmpty(values.descEn),
    };
    const outcome = await callApi(() => rolesApi.updateRole(client, role.code, body));
    setSaving(false);
    if (!outcome.ok) {
      const fieldErrors = serverNameErrors(outcome.failure);
      setErrors(fieldErrors);
      setFailure(outcome.failure);
      return Object.keys(fieldErrors).length > 0;
    }
    onSaved(outcome.data);
    return false;
  }

  return (
    <RolesDialog
      title={t('rename.title')}
      description={role.is_system ? t('rename.systemNote') : undefined}
      saving={saving}
      failure={failure}
      summary={Object.keys(errors).length > 0 && !failure ? t('create.summary') : null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('common.save')}
      wide
    >
      <NameFields values={values} errors={errors} onChange={setValues} namesLocked={role.is_system} />
    </RolesDialog>
  );
}

/** «حذف الدور» (spec 06 §2.4): with users → no delete button, a link to the users tab instead. */
export function DeleteRoleDialog({ role, onClose }: { role: RoleView; onClose: () => void }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const inUse = role.user_count > 0;
  const name = roleName(role);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => rolesApi.deleteRole(client, role.code));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onClose();
    navigate('/admin/roles');
    return false;
  }

  return (
    <RolesDialog
      title={t('deleteDialog.title', { role: name })}
      saving={saving}
      failure={failure}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={inUse ? null : t('deleteDialog.submit')}
      submitVariant="destructive"
    >
      {inUse ? (
        <>
          <p className="text-sm">{t('deleteDialog.inUse', { users: t('usersCount', { count: role.user_count }) })}</p>
          <div>
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                onClose();
                navigate(`/admin/roles/${encodeURIComponent(role.code)}?tab=users`);
              }}
            >
              {t('deleteDialog.goUsers')}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-sm">{t('deleteDialog.confirm', { role: name })}</p>
      )}
    </RolesDialog>
  );
}

/** The three change lists (grant / remove / reach), shared by the save review and the history details. */
export function ChangeList({
  changes,
  catalog,
}: {
  changes: DraftChanges;
  catalog: ReadonlyMap<string, PermissionView> | null;
}) {
  const { t } = useRolesTranslation();
  const label = usePermissionLabel();
  const reach = useReachLabel();
  const sensitive = (code: string) => (catalog?.get(code)?.sensitive ? <SensitiveMark /> : null);
  return (
    <ul className="flex flex-col gap-1.5 text-sm">
      {changes.added.map((grant) => (
        <li key={`add-${grant.code}`} className="flex gap-2">
          <span aria-hidden="true" className="font-semibold text-success-fg">
            +
          </span>
          <span>
            {t('review.add', { perm: label(grant.code), reach: reach(grant.reach) })}
            {sensitive(grant.code)}
          </span>
        </li>
      ))}
      {changes.removed.map((code) => (
        <li key={`remove-${code}`} className="flex gap-2">
          <span aria-hidden="true" className="font-semibold text-danger-fg">
            −
          </span>
          <span>{t('review.remove', { perm: label(code) })}</span>
        </li>
      ))}
      {changes.reachChanged.map((change) => (
        <li key={`reach-${change.code}`} className="flex gap-2">
          <span aria-hidden="true" className="font-semibold text-info-fg">
            ~
          </span>
          <span>
            {t('review.reach', { perm: label(change.code), from: reach(change.from), to: reach(change.to) })}
            {sensitive(change.code)}
          </span>
        </li>
      ))}
    </ul>
  );
}

const REASON_MAX = 300;

/** Save review (spec 06 §2.1): who is affected, the three lists, optional reason, named save button. */
export function SaveReviewDialog({
  role,
  changes,
  catalog,
  sensitiveWide,
  saving,
  failure,
  onClose,
  onConfirm,
  onRefresh,
}: {
  role: RoleView;
  changes: DraftChanges;
  catalog: ReadonlyMap<string, PermissionView> | null;
  /** A sensitive code is added/widened and some holder is assigned to the whole company. */
  sensitiveWide: boolean;
  saving: boolean;
  failure: ApiFailure | null;
  onClose: () => void;
  onConfirm: (reason: string | null) => void;
  onRefresh: () => void;
}) {
  const { t } = useRolesTranslation();
  const roleName = useRoleName();
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState(false);
  const stale = failure?.details.some((detail) => detail.code === 'STALE_VERSION') ?? false;

  return (
    <RolesDialog
      title={t('review.title', { role: roleName(role) })}
      description={t('affected', { count: role.user_count })}
      saving={saving}
      failure={failure}
      onClose={onClose}
      onSubmit={() => {
        if (reason.trim().length > REASON_MAX) {
          setReasonError(true);
          return true;
        }
        setReasonError(false);
        onConfirm(nullIfEmpty(reason));
        return false;
      }}
      submitLabel={stale ? null : t('saveApply', { count: role.user_count })}
      wide
    >
      {stale ? (
        <div>
          <Button type="button" variant="outline" onClick={onRefresh}>
            {t('common.refresh')}
          </Button>
        </div>
      ) : null}
      <ChangeList changes={changes} catalog={catalog} />
      {sensitiveWide ? (
        <InlineMessage tone="warning">{t('review.sensitiveWide')}</InlineMessage>
      ) : null}
      <Field label={t('review.reason')} hint={t('review.reasonHint')} error={reasonError ? t('review.reasonTooLong') : undefined}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={2}
            className={cn(controlClasses, 'h-auto py-2')}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
          />
        )}
      </Field>
    </RolesDialog>
  );
}

/**
 * «إعادة الصلاحيات الافتراضية». The contract has no "shipped defaults" read, so the diff cannot be shown
 * before the restore (gap listed in card T-0145w); the history shows it after.
 */
export function RestoreDefaultsDialog({ role, onClose, onDone }: { role: RoleView; onClose: () => void; onDone: (role: RoleView, changes: DraftChanges) => void }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => rolesApi.restoreDefaults(client, role.code, { expected_version: role.version }));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onDone(outcome.data.role, {
      added: outcome.data.added,
      removed: outcome.data.removed,
      reachChanged: outcome.data.reach_changed,
    });
    return false;
  }

  return (
    <RolesDialog
      title={t('restoreDialog.title', { role: roleName(role) })}
      saving={saving}
      failure={failure}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('restoreDialog.submit')}
      submitVariant="destructive"
    >
      <p className="text-sm">{t('restoreDialog.confirm', { role: roleName(role) })}</p>
      <p className="text-sm text-muted-foreground">{t('restoreDialog.unknownDefaults')}</p>
      <p className="text-sm">{t('affected', { count: role.user_count })}</p>
    </RolesDialog>
  );
}

/** «إزالة الدور» from one user (confirm, LAST_OWNER refused with its own sentence). */
export function UnassignDialog({
  membershipId,
  userLabel,
  role,
  onClose,
  onDone,
}: {
  membershipId: string;
  userLabel: string;
  role: Pick<RoleView, 'code' | 'name_ar' | 'name_en'>;
  onClose: () => void;
  onDone: () => void;
}) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => rolesApi.unassign(client, membershipId, role.code));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onDone();
    return false;
  }

  return (
    <RolesDialog
      title={t('users.unassignTitle', { role: roleName(role) })}
      saving={saving}
      failure={failure}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('users.unassign')}
      submitVariant="destructive"
    >
      <p className="text-sm">{t('users.unassignConfirm', { role: roleName(role), user: userLabel })}</p>
    </RolesDialog>
  );
}
