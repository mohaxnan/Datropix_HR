import { PencilIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, Notice } from '@/modules/approvals/approvalsUi';
import { AccessoriesField, CustodyForm, type OnClose, textareaClasses, useSave } from './CustodyForm';
import { custodyApi } from './custodyApi';
import {
  MONTHS_MAX,
  type TypeFormValues,
  UNDERTAKING_MAX,
  UNDERTAKING_MIN,
  type UndertakingFormValues,
  TYPE_NAME_MAX,
  typeFormOf,
  validateType,
  validateUndertaking,
} from './custodyModel';
import { ASSET_CATEGORIES, type AssetCategory, type CustodyType, type CustodyUndertaking, NUMBER_KINDS, type NumberKind } from './custodyTypes';
import { CustodyTabs, RowButton } from './custodyUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type TypesDialog = { kind: 'type'; type: CustodyType | null } | { kind: 'undertaking'; undertaking: CustodyUndertaking };

/** `/custody/types`: the company's own kinds of items, and the text an employee accepts with a receipt. */
export function CustodyTypesPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const list = useApiLoad(() => custodyApi.types(client), [client]);
  const [dialog, setDialog] = useState<TypesDialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const mayChange = can(PERMISSION.custodyAssetManage);

  const done = (text: string) => {
    setDialog(null);
    setNotice(text);
    list.reload();
    setVersion((n) => n + 1);
  };
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) list.reload();
  };
  return (
    <>
      <PageHeader
        title={t('types.title')}
        subtitle={t('types.subtitle')}
        actions={
          mayChange ? (
            <Button type="button" onClick={() => setDialog({ kind: 'type', type: null })}>
              <PlusIcon aria-hidden="true" />
              {t('types.add')}
            </Button>
          ) : null
        }
      />
      <CustodyTabs current={CUSTODY_PATHS.types} />
      <Notice text={notice} />
      <UndertakingCard key={version} onEdit={mayChange ? (undertaking) => setDialog({ kind: 'undertaking', undertaking }) : null} />
      <section aria-labelledby="custody-types" className="mt-8 flex flex-col gap-3">
        <h2 id="custody-types" className="text-lg font-semibold">
          {t('types.list')}
        </h2>
        {list.state.status === 'loading' ? (
          <LoadingState lines={6} />
        ) : list.state.status === 'failed' ? (
          <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />
        ) : (
          <ul className="grid gap-3 lg:grid-cols-2">
            {list.state.data.items.map((type) => (
              <TypeCard key={type.id} type={type} onEdit={mayChange ? () => setDialog({ kind: 'type', type }) : null} />
            ))}
          </ul>
        )}
      </section>
      {dialog?.kind === 'type' ? (
        <TypeDialog type={dialog.type} onClose={close} onSaved={(type) => done(t(!dialog.type ? 'done.typeAdded' : type.active ? 'done.typeSaved' : 'done.typeArchived', { name: type.name_ar }))} />
      ) : null}
      {dialog?.kind === 'undertaking' ? (
        <UndertakingDialog undertaking={dialog.undertaking} onClose={close} onSaved={(saved) => done(t('done.undertaking', { n: saved.version }))} />
      ) : null}
    </>
  );
}

function TypeCard({ type, onEdit }: { type: CustodyType; onEdit: (() => void) | null }) {
  const { t } = useCustodyTranslation();
  const facts = [
    t(`number.${type.number_kind}`),
    type.return_months === null ? null : t('types.months', { count: type.return_months }),
    t(type.undertaking_required ? 'types.withUndertaking' : 'types.noUndertaking'),
  ].filter((fact) => fact !== null);
  return (
    <li className="flex min-w-0 flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-semibold wrap-anywhere">{type.name_ar}</h3>
          <p className="text-muted-foreground" lang="en" dir="ltr">
            {type.name_en}
          </p>
        </div>
        {type.active ? null : <span className="rounded-badge border border-border bg-muted px-2 py-0.5 text-xs font-medium">{t('types.archived')}</span>}
      </div>
      <p className="text-muted-foreground">{facts.join(' · ')}</p>
      {type.accessories.length > 0 ? (
        <p className="wrap-anywhere">
          {t('types.usual')}: {type.accessories.join(t('common.comma'))}
        </p>
      ) : null}
      {onEdit ? (
        <div>
          <RowButton icon={PencilIcon} label={t('assets.edit')} of={type.name_ar} onClick={onEdit} />
        </div>
      ) : null}
    </li>
  );
}

function UndertakingCard(props: { onEdit: ((undertaking: CustodyUndertaking) => void) | null }) {
  const { can } = usePermissions();
  return can(PERMISSION.custodyAssignmentRead) ? <LoadedUndertaking {...props} /> : null;
}

function LoadedUndertaking({ onEdit }: { onEdit: ((undertaking: CustodyUndertaking) => void) | null }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => custodyApi.undertaking(client), [client]);
  return (
    <section aria-labelledby="custody-undertaking" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 id="custody-undertaking" className="text-lg font-semibold">
            {t('undertaking.title')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('undertaking.hint')}</p>
        </div>
        {state.status === 'ready' && onEdit ? <RowButton icon={PencilIcon} label={t('undertaking.edit')} onClick={() => onEdit(state.data)} /> : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <>
          <div className="grid gap-3 lg:grid-cols-2">
            <p lang="ar" dir="rtl" className="rounded-input bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
              {state.data.text_ar}
            </p>
            <p lang="en" dir="ltr" className="rounded-input bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
              {state.data.text_en}
            </p>
          </div>
          <p className="text-xs text-muted-foreground">{t('undertaking.version', { n: state.data.version, date: dates.instant(state.data.created_at) })}</p>
        </>
      )}
    </section>
  );
}

/** Add a type, or change one. Its category never changes; archiving takes it off every new item and request. */
function TypeDialog({ type, onClose, onSaved }: { type: CustodyType | null; onClose: OnClose; onSaved: (type: CustodyType) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<TypeFormValues>(() => typeFormOf(type));
  const form = useSave<TypeFormValues>();
  const set = <K extends keyof TypeFormValues>(key: K, value: TypeFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof TypeFormValues) => (form.errors[key] ? t(form.errors[key]!, { max: MONTHS_MAX }) : undefined);

  async function submit() {
    const { errors, body } = validateType(values);
    form.setErrors(errors);
    if (!body) return true;
    const { category, active, ...common } = body;
    return form.save(
      () => callApi(() => (type ? custodyApi.updateType(client, type.id, { ...common, active }) : custodyApi.createType(client, { ...common, category }))),
      onSaved,
    );
  }

  return (
    <CustodyForm
      state={form}
      title={type ? t('types.editTitle', { name: type.name_ar }) : t('types.addTitle')}
      description={t(type ? 'types.editHint' : 'types.addHint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('asset.save')}
    >
      {type ? null : (
        <Field label={t('field.category')} hint={t('types.categoryHint')} required error={err('category')}>
          {(control) => (
            <Select {...control} name="category" value={values.category} onChange={(event) => set('category', event.target.value as AssetCategory | '')}>
              <option value="">{t('field.pickCategory')}</option>
              {ASSET_CATEGORIES.map((category) => (
                <option key={category} value={category}>
                  {t(`category.${category}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('types.nameAr')} required error={err('name_ar')}>
        {(control) => <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={TYPE_NAME_MAX} value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />}
      </Field>
      <Field label={t('types.nameEn')} required error={err('name_en')}>
        {(control) => <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={TYPE_NAME_MAX} value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />}
      </Field>
      <Field label={t('types.number')} required error={err('number_kind')}>
        {(control) => (
          <Select {...control} name="number_kind" value={values.number_kind} onChange={(event) => set('number_kind', event.target.value as NumberKind)}>
            {NUMBER_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {t(`number.${kind}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <AccessoriesField usual={[]} value={values.accessories} onChange={(accessories) => set('accessories', accessories)} hint={t('types.accessoriesHint')} />
      {err('accessories') ? <p className="text-xs font-medium text-danger-fg">{err('accessories')}</p> : null}
      <Field label={t('types.monthsLabel')} hint={t('types.monthsHint')} error={err('return_months')}>
        {(control) => (
          <Input
            {...control}
            name="return_months"
            inputMode="numeric"
            dir="ltr"
            className="max-w-40"
            value={values.return_months}
            onChange={(event) => set('return_months', event.target.value)}
          />
        )}
      </Field>
      <div className="flex flex-col gap-1">
        <CheckboxField name="undertaking_required" label={t('types.undertaking')} checked={values.undertaking_required} onChange={(on) => set('undertaking_required', on)} />
        <p className="text-xs text-muted-foreground">{t('types.undertakingHint')}</p>
      </div>
      {type ? (
        <div className="flex flex-col gap-1">
          <CheckboxField name="archived" label={t('types.archive')} checked={!values.active} onChange={(on) => set('active', !on)} />
          <p className="text-xs text-muted-foreground">{t('types.archiveHint')}</p>
        </div>
      ) : null}
    </CustodyForm>
  );
}

/** A new wording: a new version; what was accepted before stays as it was accepted. */
function UndertakingDialog({ undertaking, onClose, onSaved }: { undertaking: CustodyUndertaking; onClose: OnClose; onSaved: (undertaking: CustodyUndertaking) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<UndertakingFormValues>({ text_ar: undertaking.text_ar, text_en: undertaking.text_en });
  const form = useSave<UndertakingFormValues>();
  const err = (key: keyof UndertakingFormValues) => (form.errors[key] ? t(form.errors[key]!, { min: UNDERTAKING_MIN, max: UNDERTAKING_MAX }) : undefined);

  async function submit() {
    const { errors, body } = validateUndertaking(values, undertaking);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.updateUndertaking(client, body)), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={t('undertaking.editTitle')}
      description={t('undertaking.editHint', { n: undertaking.version + 1 })}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('undertaking.submit')}
    >
      {(['text_ar', 'text_en'] as const).map((key) => (
        <Field key={key} label={t(`undertaking.${key}`)} required error={err(key)}>
          {(control) => (
            <textarea
              {...control}
              name={key}
              rows={5}
              lang={key === 'text_ar' ? 'ar' : 'en'}
              dir={key === 'text_ar' ? 'rtl' : 'ltr'}
              maxLength={UNDERTAKING_MAX}
              className={textareaClasses}
              value={values[key]}
              onChange={(event) => setValues({ ...values, [key]: event.target.value })}
            />
          )}
        </Field>
      ))}
      <InlineMessage tone="info">{t('undertaking.effect')}</InlineMessage>
    </CustodyForm>
  );
}
