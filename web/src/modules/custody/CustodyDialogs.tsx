import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { CustodyForm, type OnClose, useSave } from './CustodyForm';
import { custodyApi } from './custodyApi';
import { type AssetFormValues, CODE_MAX, EMPTY_ASSET_FORM, NAME_MAX, NOTE_MAX, SERIAL_MAX, assetFormOf, maintenanceOf, stateOf, validateAsset } from './custodyModel';
import { ASSET_CATEGORIES, type Asset, type AssetCategory } from './custodyTypes';
import { useTypeName } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

/** Add an asset to the catalog, or edit one (the code never changes once saved). */
export function AssetDialog({ asset, onClose, onSaved }: { asset: Asset | null; onClose: OnClose; onSaved: (asset: Asset) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<AssetFormValues>(() => (asset ? assetFormOf(asset) : EMPTY_ASSET_FORM));
  const form = useSave<AssetFormValues>();
  const { errors, setErrors, save } = form;
  const set = (key: keyof AssetFormValues, value: string) => setValues((current) => ({ ...current, [key]: value }));
  const typeName = useTypeName();
  const list = useApiLoad(() => custodyApi.types(client), [client]);
  // Archived types take no new item; the item's own type stays in the list.
  const types = list.state.status === 'ready' ? list.state.data.items.filter((type) => type.active || type.id === values.type_id) : [];
  const type = types.find((candidate) => candidate.id === values.type_id);
  // An unchanged type is not sent: the server keeps it, also an archived one.
  const changedType = values.type_id && values.type_id !== asset?.custody_type?.id ? { type_id: values.type_id } : {};
  const err = (key: keyof AssetFormValues) => (errors[key] ? t(errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateAsset(values);
    setErrors(next);
    if (!body) return true;
    return save(
      () =>
        callApi(() =>
          asset
            ? custodyApi.updateAsset(client, asset.id, {
                category: body.category,
                name: body.name,
                serial_number: body.serial_number,
                value: body.value,
                note: body.note,
                ...changedType,
              })
            : custodyApi.createAsset(client, { ...body, ...changedType }),
        ),
      onSaved,
    );
  }

  return (
    <CustodyForm
      state={form}
      title={asset ? t('asset.editTitle') : t('asset.addTitle')}
      description={t('asset.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('asset.save')}
    >
      <Field label={t('field.code')} hint={asset ? t('field.codeFixed') : t('field.codeHint')} required error={err('asset_code')}>
        {(control) => (
          <Input
            {...control}
            name="asset_code"
            dir="ltr"
            maxLength={CODE_MAX}
            disabled={!!asset}
            value={values.asset_code}
            onChange={(event) => set('asset_code', event.target.value)}
          />
        )}
      </Field>
      {list.state.status === 'failed' ? (
        <Field label={t('field.category')} required error={err('category')}>
          {(control) => (
            <Select {...control} name="category" value={values.category} onChange={(event) => set('category', event.target.value as AssetCategory)}>
              <option value="">{t('field.pickCategory')}</option>
              {ASSET_CATEGORIES.map((category) => (
                <option key={category} value={category}>
                  {t(`category.${category}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : (
        <Field label={t('type.label')} required error={err('category') ?? err('type_id')}>
          {(control) => (
            <Select
              {...control}
              name="type_id"
              value={values.type_id}
              onChange={(event) => {
                const picked = types.find((candidate) => candidate.id === event.target.value);
                setValues((current) => ({ ...current, type_id: picked?.id ?? '', category: picked?.category ?? '' }));
              }}
            >
              <option value="">{list.state.status === 'loading' ? t('common.loading') : t('type.pick')}</option>
              {types.map((candidate) => (
                <option key={candidate.id} value={candidate.id}>
                  {typeName(candidate)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('field.name')} hint={t('field.nameHint')} required error={err('name')}>
        {(control) => <Input {...control} name="name" maxLength={NAME_MAX} value={values.name} onChange={(event) => set('name', event.target.value)} />}
      </Field>
      <Field label={t(type && type.number_kind !== 'NONE' ? `number.${type.number_kind}` : 'field.serial')} error={err('serial_number')}>
        {(control) => (
          <Input {...control} name="serial_number" dir="ltr" maxLength={SERIAL_MAX} value={values.serial_number} onChange={(event) => set('serial_number', event.target.value)} />
        )}
      </Field>
      <Field label={t('field.value')} hint={t('field.valueHint')} error={err('value')}>
        {(control) => <Input {...control} name="value" inputMode="decimal" dir="ltr" value={values.value} onChange={(event) => set('value', event.target.value)} />}
      </Field>
      <Field label={t('field.note')} error={err('note')}>
        {(control) => <Input {...control} name="note" maxLength={NOTE_MAX} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
    </CustodyForm>
  );
}

/** Send an item in stock to maintenance, or put one back: repaired, or lost and found again. */
export function MaintenanceDialog({ asset, onClose, onSaved }: { asset: Asset; onClose: OnClose; onSaved: (asset: Asset) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const form = useSave<Record<string, never>>();
  const move = maintenanceOf(stateOf(asset)) ?? 'send';
  return (
    <CustodyForm
      state={form}
      title={t(`maintenance.${move}.title`, { name: asset.name })}
      description={t(`maintenance.${move}.hint`)}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.setMaintenance(client, asset.id, move === 'send')), onSaved, () => undefined)}
      submitLabel={t(`maintenance.${move}.submit`)}
    />
  );
}

/** Retire an asset (it leaves the catalog for good; only when it is not with an employee). */
export function RetireDialog({ asset, onClose, onSaved }: { asset: Asset; onClose: OnClose; onSaved: (asset: Asset) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const form = useSave<Record<string, never>>();
  return (
    <CustodyForm
      state={form}
      title={t('retire.title', { name: asset.name })}
      description={t('retire.hint')}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.retireAsset(client, asset.id)), onSaved, () => undefined)}
      submitLabel={t('retire.submit')}
      submitVariant="destructive"
    />
  );
}
