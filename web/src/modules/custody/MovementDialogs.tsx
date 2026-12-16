import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { AccessoriesField, CustodyForm, MissingField, type OnClose, textareaClasses, useSave } from './CustodyForm';
import { CUSTODY_MAX_PAGE, custodyApi } from './custodyApi';
import {
  type AssignFormValues,
  NOTE_MAX,
  type ReturnFormValues,
  type TransferFormValues,
  proposedReturn,
  typeOfAsset,
  validateAssign,
  validateReturn,
  validateTransfer,
} from './custodyModel';
import {
  type Asset,
  type Assignment,
  type Condition,
  type CustodyRequest,
  HANDOVER_CONDITIONS,
  RETURN_CONDITIONS,
  TRANSFER_CONDITIONS,
} from './custodyTypes';
import { DisputeNote, Money, useTypeName } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

// HR moves an item: hand over, take back, pass on, correct or cancel a hand-over.

/** Who can get an item: everybody in reach but the officer himself (a second person does that: OWN_CUSTODY). */
function useReceivers() {
  const directory = useEmployeeDirectory({ activeOnly: true });
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  return { directory, receivers: directory.list.filter((employee) => employee.id !== myId) };
}

/**
 * Hand an asset to an employee. Opened from an asset (the employee is picked), from an employee (an available
 * asset is picked) or from his approved request (an asset of that type is picked). `signed_form` = the paper
 * acknowledgement was signed at handover; otherwise the employee acknowledges in the app.
 */
export function AssignDialog({
  asset,
  employeeId,
  request,
  onClose,
  onSaved,
}: {
  asset?: Asset;
  employeeId?: string;
  /** His approved request: the hand-over completes it. */
  request?: CustodyRequest;
  onClose: OnClose;
  onSaved: (assignment: Assignment) => void;
}) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { directory, receivers } = useReceivers();
  const typeName = useTypeName();
  const typeList = useApiLoad(() => custodyApi.types(client), [client]);
  const types = typeList.state.status === 'ready' ? typeList.state.data.items : [];
  const fixedEmployee = request?.employee_id ?? employeeId;
  const [picked, setPicked] = useState<Asset | null>(asset ?? null);
  const [values, setValues] = useState<AssignFormValues>({
    employee_id: fixedEmployee ?? '',
    asset_id: asset?.id ?? '',
    assigned_on: today,
    condition: 'GOOD',
    expected_return_on: request?.expected_return_on ?? '',
    accessories: [],
    signed_form: false,
    note: '',
  });
  /** Null until it is changed by hand: until then the form shows what the type proposes. */
  const [accessories, setAccessories] = useState<string[] | null>(null);
  const [returnOn, setReturnOn] = useState<string | null>(request?.expected_return_on ?? null);
  const form = useSave<AssignFormValues>();
  const set = <K extends keyof AssignFormValues>(key: K, value: AssignFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof AssignFormValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  const type = picked ? typeOfAsset(picked, types) : undefined;
  const proposed = proposedReturn(values.assigned_on, type?.return_months ?? null);
  const shown: AssignFormValues = { ...values, accessories: accessories ?? type?.accessories ?? [], expected_return_on: returnOn ?? proposed };

  async function submit() {
    const { errors: next, body } = validateAssign(shown, today);
    form.setErrors(next);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.assign(client, request ? { ...body, request_id: request.id } : body)), onSaved);
  }

  const forWhom = fixedEmployee ? directory.name(fixedEmployee) : '';
  return (
    <CustodyForm
      state={form}
      title={asset ? t('assign.titleAsset', { name: asset.name }) : forWhom ? t('assign.titleFor', { name: forWhom }) : t('assign.title')}
      description={request ? t('assign.forRequest', { type: typeName(request.custody_type) }) : t('assign.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('assign.submit')}
    >
      {fixedEmployee ? null : (
        <Field label={t('field.employee')} required error={err('employee_id')}>
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={receivers}
              value={values.employee_id}
              onChange={(id) => set('employee_id', id)}
              placeholder={t('field.pickEmployee')}
            />
          )}
        </Field>
      )}
      {asset ? null : (
        <AvailableAssetField
          typeId={request?.custody_type?.id}
          value={values.asset_id}
          onChange={(next) => {
            setPicked(next);
            setAccessories(null);
            set('asset_id', next?.id ?? '');
          }}
          error={err('asset_id')}
        />
      )}
      <Field label={t('field.assignedOn')} required error={err('assigned_on')}>
        {(control) => (
          <Input {...control} type="date" name="assigned_on" max={today} value={values.assigned_on} onChange={(event) => set('assigned_on', event.target.value)} />
        )}
      </Field>
      <ConditionField label={t('field.conditionOut')} conditions={HANDOVER_CONDITIONS} value={values.condition} onChange={(condition) => set('condition', condition as Condition)} error={err('condition')} />
      {/* After an asset is chosen: the list belongs to its type. */}
      {picked ? <AccessoriesField key={picked.id} usual={type?.accessories ?? []} value={shown.accessories} onChange={setAccessories} hint={t('field.accessoriesHint')} /> : null}
      <ExpectedReturnField
        value={shown.expected_return_on}
        min={values.assigned_on}
        onChange={setReturnOn}
        error={err('expected_return_on')}
        hint={type?.return_months && returnOn === null ? t('field.expectedReturnProposed', { type: typeName(type) }) : undefined}
      />
      <div className="flex flex-col gap-1">
        <CheckboxField name="signed_form" label={t('field.signedForm')} checked={values.signed_form} onChange={(checked) => set('signed_form', checked)} />
        <p className="text-xs text-muted-foreground">{values.signed_form ? t('field.signedFormOn') : t('field.signedFormOff')}</p>
      </div>
      <NoteField value={values.note} onChange={(note) => set('note', note)} error={err('note')} />
    </CustodyForm>
  );
}

/** The assets in stock to pick from (up to one page of 200), first those of the type that was asked for. */
function AvailableAssetField({
  typeId,
  value,
  onChange,
  error,
}: {
  typeId?: string;
  value: string;
  onChange: (asset: Asset | null) => void;
  error: string | undefined;
}) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [anyType, setAnyType] = useState(false);
  const only = anyType ? undefined : typeId;
  const available = useApiLoad(() => custodyApi.listAssets(client, { state: 'AVAILABLE', type_id: only, limit: CUSTODY_MAX_PAGE }), [client, only]);
  const assets = available.state.status === 'ready' ? available.state.data.items : [];
  const hint =
    available.state.status === 'ready' && assets.length === 0
      ? t(only ? 'assign.noneOfType' : 'assign.noneAvailable')
      : available.state.status === 'failed'
        ? t('assign.assetsFailed')
        : undefined;
  return (
    <div className="flex flex-col gap-1">
      <Field label={t('field.asset')} hint={hint} required error={error}>
        {(control) => (
          <Select {...control} name="asset_id" value={value} onChange={(event) => onChange(assets.find((item) => item.id === event.target.value) ?? null)}>
            <option value="">{available.state.status === 'loading' ? t('common.loading') : t('field.pickAsset')}</option>
            {assets.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name} · {item.asset_code}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {typeId ? (
        <CheckboxField
          name="any_type"
          label={t('assign.anyType')}
          checked={anyType}
          onChange={(on) => {
            setAnyType(on);
            onChange(null);
          }}
        />
      ) : null}
    </div>
  );
}

function ConditionField({
  label,
  conditions,
  value,
  onChange,
  error,
}: {
  label: string;
  conditions: readonly Condition[];
  value: Condition | '';
  onChange: (condition: Condition | '') => void;
  error: string | undefined;
}) {
  const { t } = useCustodyTranslation();
  return (
    <Field label={label} required error={error}>
      {(control) => (
        <Select {...control} name="condition" value={value} onChange={(event) => onChange(event.target.value as Condition | '')}>
          {value === '' ? <option value="">{t('field.pickCondition')}</option> : null}
          {conditions.map((condition) => (
            <option key={condition} value={condition}>
              {t(`condition.${condition}`)}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

function ExpectedReturnField({ value, min, onChange, error, hint }: { value: string; min: string; onChange: (value: string) => void; error: string | undefined; hint?: string }) {
  const { t } = useCustodyTranslation();
  return (
    <Field label={t('field.expectedReturn')} hint={hint ?? t('field.expectedReturnHint')} error={error}>
      {(control) => <Input {...control} type="date" name="expected_return_on" min={min} value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

function NoteField({ value, onChange, error }: { value: string; onChange: (value: string) => void; error: string | undefined }) {
  const { t } = useCustodyTranslation();
  return (
    <Field label={t('field.note')} error={error}>
      {(control) => <textarea {...control} name="note" rows={2} maxLength={NOTE_MAX} className={textareaClasses} value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

/** Record the return of an assignment, with its condition (LOST when it is not given back) and what did not come with it. */
export function ReturnDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (assignment: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [values, setValues] = useState<ReturnFormValues>({ returned_on: today, condition: '', accessories_missing: [], note: '' });
  const form = useSave<ReturnFormValues>();
  const set = <K extends keyof ReturnFormValues>(key: K, value: ReturnFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof ReturnFormValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateReturn(values, { today, assignedOn: assignment.assigned_on });
    form.setErrors(next);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.returnAssignment(client, assignment.id, body)), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={t('return.title', { name: assignment.asset_name })}
      description={t('return.hint', { date: dates.civil(assignment.assigned_on), condition: t(`condition.${assignment.condition_out}`) })}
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
      <ConditionField label={t('field.conditionIn')} conditions={RETURN_CONDITIONS} value={values.condition} onChange={(condition) => set('condition', condition)} error={err('condition')} />
      {values.condition === 'LOST' || values.condition === 'DAMAGED' ? (
        <p role="note" className="rounded-card border border-warning-border bg-warning-bg p-3 text-sm text-warning-fg">
          {t(values.condition === 'LOST' ? 'return.lostHint' : 'return.damagedHint')}
          {assignment.value !== null ? (
            <>
              {' '}
              {t('return.bookValue')} <Money halalas={assignment.value} unit />
            </>
          ) : null}
        </p>
      ) : null}
      <MissingField handedOver={assignment.accessories ?? []} value={values.accessories_missing} onChange={(missing) => set('accessories_missing', missing)} />
      <NoteField value={values.note} onChange={(note) => set('note', note)} error={err('note')} />
    </CustodyForm>
  );
}

/** Pass an item on to another employee in one step: his part ends, and the new holder confirms the receipt. */
export function TransferDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (opened: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { directory, receivers } = useReceivers();
  const [values, setValues] = useState<TransferFormValues>({
    to_employee_id: '',
    transferred_on: today,
    condition: '',
    accessories_missing: [],
    expected_return_on: '',
    note: '',
  });
  const form = useSave<TransferFormValues>();
  const set = <K extends keyof TransferFormValues>(key: K, value: TransferFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof TransferFormValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateTransfer(values, { today, assignedOn: assignment.assigned_on });
    form.setErrors(next);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.transfer(client, assignment.id, body)), ({ opened }) => onSaved(opened));
  }

  return (
    <CustodyForm
      state={form}
      title={t('transfer.title', { name: assignment.asset_name })}
      description={t('transfer.hint', { name: directory.name(assignment.employee_id) || t('common.unknownEmployee') })}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('transfer.submit')}
    >
      <Field label={t('field.toEmployee')} required error={err('to_employee_id')}>
        {(control) => (
          <EmployeeSelect
            control={control}
            name="to_employee_id"
            employees={receivers.filter((employee) => employee.id !== assignment.employee_id)}
            value={values.to_employee_id}
            onChange={(id) => set('to_employee_id', id)}
            placeholder={t('field.pickEmployee')}
          />
        )}
      </Field>
      <Field label={t('field.transferredOn')} required error={err('transferred_on')}>
        {(control) => (
          <Input
            {...control}
            type="date"
            name="transferred_on"
            min={assignment.assigned_on}
            max={today}
            value={values.transferred_on}
            onChange={(event) => set('transferred_on', event.target.value)}
          />
        )}
      </Field>
      <div className="flex flex-col gap-1">
        <ConditionField label={t('field.conditionNow')} conditions={TRANSFER_CONDITIONS} value={values.condition} onChange={(condition) => set('condition', condition)} error={err('condition')} />
        <p className="text-xs text-muted-foreground">{t('transfer.notDamaged')}</p>
      </div>
      <MissingField handedOver={assignment.accessories ?? []} value={values.accessories_missing} onChange={(missing) => set('accessories_missing', missing)} />
      <ExpectedReturnField value={values.expected_return_on} min={values.transferred_on} onChange={(value) => set('expected_return_on', value)} error={err('expected_return_on')} />
      <NoteField value={values.note} onChange={(note) => set('note', note)} error={err('note')} />
    </CustodyForm>
  );
}

/** The employee objected: HR puts down what was really handed over and asks him to confirm again. */
export function CorrectDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (assignment: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [condition, setCondition] = useState<Condition>(assignment.condition_out);
  const [accessories, setAccessories] = useState<string[]>(assignment.accessories ?? []);
  const form = useSave<{ condition: Condition; accessories: string[] }>();
  return (
    <CustodyForm
      state={form}
      title={t('correct.title', { name: assignment.asset_name })}
      description={t('correct.hint')}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.correct(client, assignment.id, { condition, accessories })), onSaved)}
      submitLabel={t('correct.submit')}
    >
      <DisputeNote assignment={assignment} />
      <ConditionField
        label={t('field.conditionOut')}
        conditions={HANDOVER_CONDITIONS}
        value={condition}
        onChange={(next) => setCondition(next as Condition)}
        error={form.errors.condition ? t(form.errors.condition) : undefined}
      />
      <AccessoriesField usual={assignment.accessories ?? []} value={accessories} onChange={setAccessories} />
    </CustodyForm>
  );
}

/** Move the day an item is expected back, or take it away. */
export function ExpectedReturnDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (assignment: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [day, setDay] = useState(assignment.expected_return_on ?? '');
  const form = useSave<{ expected_return_on: string }>();
  return (
    <CustodyForm
      state={form}
      title={t('expected.title', { name: assignment.asset_name })}
      description={t('expected.hint')}
      onClose={onClose}
      onSubmit={() => {
        if (day && day < today) {
          form.setErrors({ expected_return_on: 'error.past' });
          return true;
        }
        form.setErrors({});
        return form.save(() => callApi(() => custodyApi.setExpectedReturn(client, assignment.id, day || null)), onSaved);
      }}
      submitLabel={t('expected.submit')}
    >
      <ExpectedReturnField value={day} min={today} onChange={setDay} error={form.errors.expected_return_on ? t(form.errors.expected_return_on) : undefined} hint={t('expected.clear')} />
    </CustodyForm>
  );
}

/** The hand-over did not take place: the item is in stock again. */
export function CancelHandoverDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (assignment: Assignment) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const form = useSave<Record<string, never>>();
  return (
    <CustodyForm
      state={form}
      title={t('cancelHandover.title', { name: assignment.asset_name })}
      description={t(assignment.request_id ? 'cancelHandover.hintRequest' : 'cancelHandover.hint')}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.cancelHandover(client, assignment.id)), onSaved, () => undefined)}
      submitLabel={t('cancelHandover.submit')}
      submitVariant="destructive"
      dismissLabel={t('cancelHandover.keep')}
    >
      <DisputeNote assignment={assignment} />
    </CustodyForm>
  );
}
