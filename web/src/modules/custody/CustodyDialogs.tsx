import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { CUSTODY_MAX_PAGE, custodyApi } from './custodyApi';
import {
  type AssetFormValues,
  type AssignFormValues,
  CODE_MAX,
  EMPTY_ASSET_FORM,
  type Errors,
  NAME_MAX,
  NOTE_MAX,
  type ReturnFormValues,
  SERIAL_MAX,
  assetFormOf,
  serverFieldError,
  validateAsset,
  validateAssign,
  validateReturn,
} from './custodyModel';
import {
  ASSET_CATEGORIES,
  type Asset,
  type AssetCategory,
  type Assignment,
  type Condition,
  HANDOVER_CONDITIONS,
  RETURN_CONDITIONS,
} from './custodyTypes';
import { Money } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** Saves, folding field problems of the server into the form (`fieldOf` maps server → form field). */
function useSave<V extends object>() {
  const [errors, setErrors] = useState<Errors<Extract<keyof V, string>>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function save<T>(
    run: () => Promise<CallOutcome<T>>,
    onDone: (data: T) => void,
    fieldOf: (server: string) => keyof V | undefined = (server) => server as keyof V,
  ): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await run();
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const fields: Errors<Extract<keyof V, string>> = {};
    for (const detail of outcome.failure.details) {
      const mapped = serverFieldError(detail);
      const key = mapped ? fieldOf(mapped.field) : undefined;
      if (mapped && key) fields[key as Extract<keyof V, string>] = mapped.key;
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }
  return { errors, setErrors, saving, failure, save };
}

/** Add an asset to the catalog, or edit one (the code never changes once saved). */
export function AssetDialog({ asset, onClose, onSaved }: { asset: Asset | null; onClose: () => void; onSaved: (asset: Asset) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<AssetFormValues>(() => (asset ? assetFormOf(asset) : EMPTY_ASSET_FORM));
  const { errors, setErrors, saving, failure, save } = useSave<AssetFormValues>();
  const set = (key: keyof AssetFormValues, value: string) => setValues((current) => ({ ...current, [key]: value }));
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
              })
            : custodyApi.createAsset(client, body),
        ),
      onSaved,
    );
  }

  return (
    <FormDialog
      title={asset ? t('asset.editTitle') : t('asset.addTitle')}
      description={t('asset.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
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
      <Field label={t('field.name')} hint={t('field.nameHint')} required error={err('name')}>
        {(control) => <Input {...control} name="name" maxLength={NAME_MAX} value={values.name} onChange={(event) => set('name', event.target.value)} />}
      </Field>
      <Field label={t('field.serial')} error={err('serial_number')}>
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
    </FormDialog>
  );
}

/**
 * Hand an asset to an employee. Opened from an asset (the employee is picked) or from an employee
 * (an AVAILABLE asset is picked). `signed_form` = the paper acknowledgement was signed at handover;
 * otherwise the employee acknowledges in the app.
 */
export function AssignDialog({
  asset,
  employeeId,
  onClose,
  onSaved,
}: {
  asset?: Asset;
  employeeId?: string;
  onClose: () => void;
  onSaved: (assignment: Assignment) => void;
}) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [values, setValues] = useState<AssignFormValues>({
    employee_id: employeeId ?? '',
    asset_id: asset?.id ?? '',
    assigned_on: today,
    condition: 'GOOD',
    signed_form: false,
    note: '',
  });
  const { errors, setErrors, saving, failure, save } = useSave<AssignFormValues>();
  const set = <K extends keyof AssignFormValues>(key: K, value: AssignFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof AssignFormValues) => (errors[key] ? t(errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateAssign(values, today);
    setErrors(next);
    if (!body) return true;
    return save(() => callApi(() => custodyApi.assign(client, body)), onSaved, (field) =>
      field === 'condition' ? 'condition' : (field as keyof AssignFormValues),
    );
  }

  return (
    <FormDialog
      title={asset ? t('assign.titleAsset', { name: asset.name }) : t('assign.title')}
      description={t('assign.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('assign.submit')}
    >
      {employeeId ? null : (
        <Field label={t('field.employee')} required error={err('employee_id')}>
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={directory.list}
              value={values.employee_id}
              onChange={(id) => set('employee_id', id)}
              placeholder={t('field.pickEmployee')}
            />
          )}
        </Field>
      )}
      {asset ? null : <AvailableAssetField value={values.asset_id} onChange={(id) => set('asset_id', id)} error={err('asset_id')} />}
      <Field label={t('field.assignedOn')} required error={err('assigned_on')}>
        {(control) => (
          <Input {...control} type="date" name="assigned_on" max={today} value={values.assigned_on} onChange={(event) => set('assigned_on', event.target.value)} />
        )}
      </Field>
      <Field label={t('field.conditionOut')} required error={err('condition')}>
        {(control) => (
          <Select {...control} name="condition" value={values.condition} onChange={(event) => set('condition', event.target.value as Condition)}>
            {HANDOVER_CONDITIONS.map((condition) => (
              <option key={condition} value={condition}>
                {t(`condition.${condition}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <div className="flex flex-col gap-1">
        <CheckboxField name="signed_form" label={t('field.signedForm')} checked={values.signed_form} onChange={(checked) => set('signed_form', checked)} />
        <p className="text-xs text-muted-foreground">{values.signed_form ? t('field.signedFormOn') : t('field.signedFormOff')}</p>
      </div>
      <Field label={t('field.note')} error={err('note')}>
        {(control) => (
          <textarea {...control} name="note" rows={2} maxLength={NOTE_MAX} className={textareaClasses} value={values.note} onChange={(event) => set('note', event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}

/** The AVAILABLE assets to pick from (up to one page of 200). */
function AvailableAssetField({ value, onChange, error }: { value: string; onChange: (id: string) => void; error: string | undefined }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const available = useApiLoad(() => custodyApi.listAssets(client, { status: 'AVAILABLE', limit: CUSTODY_MAX_PAGE }), [client]);
  const assets = available.state.status === 'ready' ? available.state.data.items : [];
  const hint =
    available.state.status === 'ready' && assets.length === 0
      ? t('assign.noneAvailable')
      : available.state.status === 'failed'
        ? t('assign.assetsFailed')
        : undefined;
  return (
    <Field label={t('field.asset')} hint={hint} required error={error}>
      {(control) => (
        <Select {...control} name="asset_id" value={value} onChange={(event) => onChange(event.target.value)}>
          <option value="">{available.state.status === 'loading' ? t('common.loading') : t('field.pickAsset')}</option>
          {assets.map((item) => (
            <option key={item.id} value={item.id}>
              {item.name} · {item.asset_code}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

/** Record the return of an assignment, with its condition — LOST when it is not given back. */
export function ReturnDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: () => void; onSaved: (assignment: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [values, setValues] = useState<ReturnFormValues>({ returned_on: today, condition: '', note: '' });
  const { errors, setErrors, saving, failure, save } = useSave<ReturnFormValues>();
  const set = (key: keyof ReturnFormValues, value: string) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof ReturnFormValues) => (errors[key] ? t(errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateReturn(values, { today, assignedOn: assignment.assigned_on });
    setErrors(next);
    if (!body) return true;
    return save(() => callApi(() => custodyApi.returnAssignment(client, assignment.id, body)), onSaved);
  }

  return (
    <FormDialog
      title={t('return.title', { name: assignment.asset_name })}
      description={t('return.hint', { date: dates.civil(assignment.assigned_on), condition: t(`condition.${assignment.condition_out}`) })}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('return.submit')}
    >
      <Field label={t('field.returnedOn')} required error={err('returned_on')}>
        {(control) => (
          <Input
            {...control}
            type="date"
            name="returned_on"
            min={assignment.assigned_on}
            max={today}
            value={values.returned_on}
            onChange={(event) => set('returned_on', event.target.value)}
          />
        )}
      </Field>
      <Field label={t('field.conditionIn')} required error={err('condition')}>
        {(control) => (
          <Select {...control} name="condition" value={values.condition} onChange={(event) => set('condition', event.target.value)}>
            <option value="">{t('field.pickCondition')}</option>
            {RETURN_CONDITIONS.map((condition) => (
              <option key={condition} value={condition}>
                {t(`condition.${condition}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {values.condition === 'LOST' ? (
        <p role="note" className="rounded-card border border-warning-border bg-warning-bg p-3 text-sm text-warning-fg">
          {t('return.lostHint')}
          {assignment.value !== null ? (
            <>
              {' '}
              {t('return.bookValue')} <Money halalas={assignment.value} unit />
            </>
          ) : null}
        </p>
      ) : null}
      <Field label={t('field.note')} error={err('note')}>
        {(control) => (
          <textarea {...control} name="note" rows={2} maxLength={NOTE_MAX} className={textareaClasses} value={values.note} onChange={(event) => set('note', event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}

/** Retire an asset (it leaves the catalog for good; only when it is not with an employee). */
export function RetireDialog({ asset, onClose, onSaved }: { asset: Asset; onClose: () => void; onSaved: (asset: Asset) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { saving, failure, save } = useSave<Record<string, never>>();
  return (
    <FormDialog
      title={t('retire.title', { name: asset.name })}
      description={t('retire.hint')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => save(() => callApi(() => custodyApi.retireAsset(client, asset.id)), onSaved, () => undefined)}
      submitLabel={t('retire.submit')}
      submitVariant="destructive"
    />
  );
}
