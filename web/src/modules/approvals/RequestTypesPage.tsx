import { CircleCheckIcon, CircleMinusIcon, ListChecksIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import {
  NAME_MAX,
  type TypeErrors,
  type TypeValues,
  serverFieldErrors,
  toTypeInput,
  typeValues,
  validateType,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import { type RequestType, SUBMIT_MODES } from './approvalsTypes';
import { Badge, CheckboxField, FormDialog, Ltr, Notice, TableRegion, tdClasses, thClasses, usePick } from './approvalsUi';
import { APPROVALS_PATHS } from './paths';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** `/admin/request-types` — the company's request types; add / edit; link to each type's approval paths. */
export function RequestTypesPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const { state, reload, setData } = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const [editing, setEditing] = useState<RequestType | 'new' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (!permissions.can(PERMISSION.approvalsTypeManage)) {
    return (
      <>
        <PageHeader title={t('types.title')} />
        <DeniedState />
      </>
    );
  }

  function saved(type: RequestType, isNew: boolean) {
    setEditing(null);
    setNotice(isNew ? t('types.created') : t('types.saved'));
    if (state.status !== 'ready') return reload();
    const items = isNew
      ? [...state.data.items, type]
      : state.data.items.map((item) => (item.id === type.id ? type : item));
    setData({ ...state.data, items });
  }

  return (
    <>
      <PageHeader
        title={t('types.title')}
        subtitle={t('types.subtitle')}
        actions={
          state.status === 'ready' ? (
            <Button type="button" onClick={() => setEditing('new')}>
              <PlusIcon aria-hidden="true" />
              {t('types.add')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={ListChecksIcon} title={t('types.emptyTitle')} description={t('types.empty')} />
      ) : (
        <TableRegion label={t('types.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('types.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('types.col.type')}</th>
                <th scope="col" className={thClasses}>{t('types.col.code')}</th>
                <th scope="col" className={thClasses}>{t('types.col.module')}</th>
                <th scope="col" className={thClasses}>{t('types.col.submitter')}</th>
                <th scope="col" className={thClasses}>{t('types.col.enabled')}</th>
                <th scope="col" className={thClasses}>{t('types.col.actions')}</th>
              </tr>
            </thead>
            <tbody>
              {state.data.items.map((type) => {
                const name = pick(type.name_ar, type.name_en);
                return (
                  <tr key={type.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <Link href={APPROVALS_PATHS.type(type.id)} className="text-primary underline-offset-4 hover:underline">
                        {name}
                      </Link>
                    </th>
                    <td className={tdClasses}>
                      <Ltr>{type.code}</Ltr>
                    </td>
                    <td className={tdClasses}>{type.module ? <Ltr>{type.module}</Ltr> : t('types.companyDefined')}</td>
                    <td className={tdClasses}>{t(`submitMode.${type.submit_mode}`)}</td>
                    <td className={tdClasses}>
                      {type.enabled ? (
                        <Badge tone="success" icon={CircleCheckIcon}>
                          {t('types.enabledYes')}
                        </Badge>
                      ) : (
                        <Badge tone="muted" icon={CircleMinusIcon}>
                          {t('types.enabledNo')}
                        </Badge>
                      )}
                    </td>
                    <td className={tdClasses}>
                      <Button type="button" size="sm" variant="outline" aria-label={t('types.edit', { name })} onClick={() => setEditing(type)}>
                        {t('common.edit')}
                      </Button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {editing ? (
        <RequestTypeDialog
          type={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(type) => saved(type, editing === 'new')}
        />
      ) : null}
    </>
  );
}

function RequestTypeDialog({
  type,
  onClose,
  onSaved,
}: {
  type: RequestType | null;
  onClose: () => void;
  onSaved: (type: RequestType) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [values, setValues] = useState<TypeValues>(() => typeValues(type));
  const [errors, setErrors] = useState<TypeErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: 'code' | 'name_ar' | 'name_en' | 'submit_mode') => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateType(values, !type);
    setErrors(found);
    if (Object.values(found).some(Boolean)) return true;
    setSaving(true);
    const input = toTypeInput(values);
    const outcome = await callApi(() =>
      type
        ? approvalsApi.updateRequestType(client, type.id, {
            name_ar: input.name_ar,
            name_en: input.name_en,
            enabled: input.enabled,
            submit_mode: input.submit_mode,
          })
        : approvalsApi.createRequestType(client, input),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['code', 'name_ar', 'name_en', 'submit_mode'] as const, {
      'code:INVALID_VALUE': 'approvals:types.codeInvalid',
    });
    setErrors(server);
    setFailure(outcome.failure);
    return Object.values(server).some(Boolean);
  }

  const error = (field: keyof TypeErrors) => (errors[field] ? t(errors[field]!) : undefined);
  return (
    <FormDialog
      title={type ? t('types.formTitleEdit', { name: pick(type.name_ar, type.name_en) }) : t('types.formTitleNew')}
      description={t('types.formDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {type ? null : (
        <Field label={t('types.field.code')} hint={t('types.hint.code')} required error={error('code')}>
          {(control) => <Input {...control} name="code" dir="ltr" autoComplete="off" value={values.code} onChange={set('code')} />}
        </Field>
      )}
      <Field label={t('types.field.name_ar')} required error={error('name_ar')}>
        {(control) => (
          <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={NAME_MAX} value={values.name_ar} onChange={set('name_ar')} />
        )}
      </Field>
      <Field label={t('types.field.name_en')} required error={error('name_en')}>
        {(control) => (
          <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={NAME_MAX} value={values.name_en} onChange={set('name_en')} />
        )}
      </Field>
      <Field label={t('types.field.submit_mode')} required error={error('submit_mode')}>
        {(control) => (
          <Select {...control} name="submit_mode" value={values.submit_mode} onChange={set('submit_mode')}>
            {SUBMIT_MODES.map((mode) => (
              <option key={mode} value={mode}>
                {t(`submitMode.${mode}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <CheckboxField
        name="enabled"
        label={t('types.field.enabled')}
        checked={values.enabled}
        onChange={(enabled) => setValues((prev) => ({ ...prev, enabled }))}
      />
    </FormDialog>
  );
}
