import { XIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { CheckboxField, FormDialog, usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { peopleApi } from '@/modules/people/peopleApi';
import { punchPlacesApi } from '../punchPlaces/punchPlacesApi';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { policiesApi } from './policiesApi';
import {
  EXCUSE_KINDS,
  EXCUSE_REASONS,
  LEGAL_MINIMUM_BP,
  NAME_MAX,
  OVERTIME_LIMITS,
  OVERTIME_RATES,
  PUNCH_CHANNELS,
  PUNCH_LOCATION_MODES,
  type PolicyErrors,
  type PolicyForm,
  REASON_LIMITS,
  type TimePolicy,
  type TimePolicyKind,
  allowsPersonal,
  allowsWork,
  basisPointsOf,
  formOf,
  readPolicyRefusal,
  shownPaths,
  toPolicyInput,
  validatePolicy,
} from './policyModel';

const WORD: Record<TimePolicyKind, string> = { OVERTIME: 'overtime', EXCUSE: 'excuse', PUNCH_CORRECTION: 'correction', PUNCH_LOCATION: 'location' };

/** A short red line under a group of boxes (a group has no single field to mark). */
function GroupError({ text }: { text: string | undefined }) {
  return text ? <p className="text-xs font-medium text-danger-fg">{text}</p> : null;
}

function Group({ legend, hint, children }: { legend: string; hint?: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{legend}</legend>
      {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
      {children}
    </fieldset>
  );
}

function Radio({ name, checked, label, onChange }: { name: string; checked: boolean; label: string; onChange: () => void }) {
  return (
    <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="radio" name={name} className="size-4 accent-primary" checked={checked} onChange={onChange} />
      {label}
    </label>
  );
}

/**
 * Create or change one attendance policy (T-0237). The fields are those of its kind; every check is said where it
 * belongs, and the server's refusals land on the same fields (contract paths).
 */
export function PolicyDialog({
  kind,
  policy,
  onClose,
  onSaved,
}: {
  kind: TimePolicyKind;
  policy: TimePolicy | null;
  onClose: () => void;
  onSaved: (policy: TimePolicy) => void;
}) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const [form, setForm] = useState<PolicyForm>(() => formOf(policy));
  const [errors, setErrors] = useState<PolicyErrors>({});
  const [general, setGeneral] = useState<string[]>([]);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function update(patch: Partial<PolicyForm>, ...paths: string[]) {
    setForm((previous) => ({ ...previous, ...patch }));
    if (paths.length > 0) setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([path]) => !paths.some((cleared) => path.startsWith(cleared)))));
    setGeneral([]);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral([]);
    const found = validatePolicy(kind, form);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toPolicyInput(kind, form, policy?.version);
    const outcome = await callApi(() => (policy ? policiesApi.update(client, policy.id, body) : policiesApi.create(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refusal = readPolicyRefusal(outcome.failure.details, shownPaths(kind, form));
    setErrors(refusal.errors);
    setGeneral(refusal.general);
    if (Object.keys(refusal.errors).length === 0 && refusal.general.length === 0) setFailure(outcome.failure);
    return Object.keys(refusal.errors).length > 0;
  }

  const error = (path: string) => (errors[path] ? t(errors[path]!) : undefined);
  const word = WORD[kind];

  return (
    <FormDialog
      title={policy ? t('policies.form.editTitle', { name: policy.name }) : t(`policies.add.${word}`)}
      description={t(`policies.form.description.${word}`)}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      wide
      stickyActions
    >
      {general.map((key) => (
        <InlineMessage key={key} tone="danger" role="alert">
          {t(key)}
        </InlineMessage>
      ))}
      <Field label={t('policies.form.name')} required hint={t('policies.form.nameHint', { max: NAME_MAX })} error={error('name')}>
        {(control) => <Input {...control} name="name" maxLength={NAME_MAX} value={form.name} onChange={(event) => update({ name: event.target.value }, 'name')} />}
      </Field>
      <Audience form={form} update={update} error={error} />
      {kind === 'OVERTIME' ? <OvertimeFields form={form} update={update} error={error} /> : null}
      {kind === 'EXCUSE' ? <ExcuseFields form={form} update={update} error={error} /> : null}
      {kind === 'PUNCH_CORRECTION' ? <CorrectionFields form={form} update={update} error={error} /> : null}
      {kind === 'PUNCH_LOCATION' ? <LocationFields form={form} update={update} error={error} wasDefault={policy?.is_default ?? false} /> : null}
    </FormDialog>
  );
}

interface PartProps {
  form: PolicyForm;
  update: (patch: Partial<PolicyForm>, ...paths: string[]) => void;
  error: (path: string) => string | undefined;
}

/** Everybody, or chosen org units (with their sub-units) and employees. */
function Audience({ form, update, error }: PartProps) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const employees = useVisibleEmployees({ activeOnly: true });
  const [choice, setChoice] = useState('');
  const people = employees.state.status === 'ready' ? employees.state.data.items : [];
  const nameOf = (id: string) => {
    const found = people.find((employee) => employee.id === id);
    return found ? person(found) : t('policies.form.unknownPerson');
  };
  const targets = ['applies_to_all', 'org_unit_ids', 'employee_ids'];

  return (
    <Group legend={t('policies.form.who')} hint={t('policies.form.whoHint')}>
      <Radio name="applies_to_all" checked={form.applies_to_all} label={t('policies.form.everybody')} onChange={() => update({ applies_to_all: true }, ...targets)} />
      <Radio name="applies_to_all" checked={!form.applies_to_all} label={t('policies.form.chosen')} onChange={() => update({ applies_to_all: false }, ...targets)} />
      <GroupError text={error('applies_to_all')} />
      {form.applies_to_all ? null : (
        <>
          <fieldset className="flex flex-col gap-1">
            <legend className="text-sm font-medium">{t('policies.form.units')}</legend>
            <p className="text-xs text-muted-foreground">{t('policies.form.unitsHint')}</p>
            {units.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('policies.form.reading')}</p> : null}
            {units.state.status === 'failed' ? <p className="text-sm text-muted-foreground">{t('policies.form.unitsFailed')}</p> : null}
            {units.state.status === 'ready'
              ? units.state.data.items.map((unit) => (
                  <CheckboxField
                    key={unit.id}
                    name="org_unit_ids"
                    label={pick(unit.name_ar, unit.name_en)}
                    checked={form.org_unit_ids.includes(unit.id)}
                    onChange={(on) =>
                      update({ org_unit_ids: on ? [...form.org_unit_ids, unit.id] : form.org_unit_ids.filter((id) => id !== unit.id) }, ...targets)
                    }
                  />
                ))
              : null}
            <GroupError text={error('org_unit_ids')} />
          </fieldset>
          <fieldset className="flex flex-col gap-2">
            <legend className="text-sm font-medium">{t('policies.form.people')}</legend>
            {form.employee_ids.length > 0 ? (
              <ul className="flex flex-wrap gap-2">
                {form.employee_ids.map((id) => (
                  <li key={id} className="inline-flex items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
                    {nameOf(id)}
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      aria-label={t('policies.form.removePerson', { name: nameOf(id) })}
                      onClick={() => update({ employee_ids: form.employee_ids.filter((other) => other !== id) }, ...targets)}
                    >
                      <XIcon aria-hidden="true" />
                    </Button>
                  </li>
                ))}
              </ul>
            ) : null}
            <div className="flex flex-wrap items-end gap-2">
              <Field className="min-w-0 flex-1" label={t('policies.form.pickPerson')} error={error('employee_ids')}>
                {(control) => (
                  <Select {...control} name="employee_pick" value={choice} onChange={(event) => setChoice(event.target.value)}>
                    <option value="">{t('policies.form.choosePerson')}</option>
                    {people
                      .filter((employee) => !form.employee_ids.includes(employee.id))
                      .map((employee) => (
                        <option key={employee.id} value={employee.id}>
                          {person(employee)}
                        </option>
                      ))}
                  </Select>
                )}
              </Field>
              <Button
                type="button"
                variant="outline"
                disabled={!choice}
                onClick={() => {
                  update({ employee_ids: [...form.employee_ids, choice] }, ...targets);
                  setChoice('');
                }}
              >
                {t('policies.form.addPerson')}
              </Button>
            </div>
          </fieldset>
        </>
      )}
    </Group>
  );
}

function OvertimeFields({ form, update, error }: PartProps) {
  const { t } = useScheduleTranslation();
  const custom = form.rate === 'CUSTOM' ? basisPointsOf(form.custom) : null;
  // Said while typing: below the law is never saved.
  const belowLaw = custom !== null && !Number.isNaN(custom) && custom < LEGAL_MINIMUM_BP;
  return (
    <>
      <Group legend={t('policies.form.pay')} hint={t('policies.form.payHint')}>
        <CheckboxField name="money" label={t('policies.form.money')} checked={form.money} onChange={(money) => update({ money }, 'overtime')} />
        {form.money ? (
          <fieldset className="flex flex-col gap-1 ps-6">
            <legend className="text-sm font-medium">{t('policies.form.rate')}</legend>
            {OVERTIME_RATES.map((rate) => (
              <Radio key={rate} name="rate" checked={form.rate === rate} label={t(`policies.rate.${rate}`)} onChange={() => update({ rate }, 'overtime.money')} />
            ))}
            {form.rate === 'CUSTOM' ? (
              <Field
                className="max-w-60"
                label={t('policies.form.custom')}
                required
                hint={t('policies.form.customHint')}
                error={error('overtime.money.multiplier_bp')}
              >
                {(control) => (
                  <Input
                    {...control}
                    name="multiplier"
                    inputMode="decimal"
                    dir="ltr"
                    autoComplete="off"
                    value={form.custom}
                    onChange={(event) => update({ custom: event.target.value }, 'overtime.money')}
                  />
                )}
              </Field>
            ) : null}
            {belowLaw && !error('overtime.money.multiplier_bp') ? (
              <InlineMessage tone="danger" role="alert">
                {t('policies.refused.BELOW_LEGAL_MINIMUM')}
              </InlineMessage>
            ) : null}
          </fieldset>
        ) : null}
        <CheckboxField name="time_off" label={t('policies.form.timeOff')} checked={form.time_off} onChange={(time_off) => update({ time_off }, 'overtime')} />
        {form.time_off ? <InlineMessage tone="warning">{t('policies.timeOff.notYet')}</InlineMessage> : null}
        <GroupError text={error('overtime')} />
      </Group>
      <Group legend={t('policies.form.limits')} hint={t('policies.form.limitsHint')}>
        <CheckboxField name="limits" label={t('policies.form.limitsOn')} checked={form.limits} onChange={(limits) => update({ limits }, 'overtime.limits')} />
        {form.limits ? (
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            {OVERTIME_LIMITS.map((limit) => (
              <Field key={limit} label={t(`policies.form.limit.${limit}`)} hint={t('policies.form.durationHint')} error={error(`overtime.limits.${limit}`)}>
                {(control) => (
                  <Input
                    {...control}
                    name={limit}
                    inputMode="numeric"
                    dir="ltr"
                    autoComplete="off"
                    value={form.overtime_limits[limit]}
                    onChange={(event) => update({ overtime_limits: { ...form.overtime_limits, [limit]: event.target.value } }, 'overtime.limits')}
                  />
                )}
              </Field>
            ))}
          </div>
        ) : null}
        <GroupError text={error('overtime.limits')} />
      </Group>
      <Group legend={t('policies.form.conditions')} hint={t('policies.form.conditionsHint')}>
        <CheckboxField name="two_punches" label={t('policies.form.twoPunches')} checked={form.two_punches} onChange={(two_punches) => update({ two_punches })} />
        <CheckboxField name="full_shift" label={t('policies.form.fullShift')} checked={form.full_shift} onChange={(full_shift) => update({ full_shift })} />
      </Group>
    </>
  );
}

function ExcuseFields({ form, update, error }: PartProps) {
  const { t } = useScheduleTranslation();
  const reasons = (['personal', 'work'] as const).filter((reason) => (reason === 'personal' ? allowsPersonal(form.reasons) : allowsWork(form.reasons)));
  return (
    <>
      <Group legend={t('policies.form.kinds')}>
        {EXCUSE_KINDS.map((excuseKind) => (
          <CheckboxField
            key={excuseKind}
            name="kinds"
            label={t(`policies.excuseKind.${excuseKind}`)}
            checked={form.kinds.includes(excuseKind)}
            onChange={(on) => update({ kinds: on ? [...form.kinds, excuseKind] : form.kinds.filter((other) => other !== excuseKind) }, 'excuse.kinds')}
          />
        ))}
        <GroupError text={error('excuse.kinds')} />
      </Group>
      <Group legend={t('policies.form.reasons')}>
        {EXCUSE_REASONS.map((value) => (
          <Radio key={value} name="reasons" checked={form.reasons === value} label={t(`policies.reasons.${value}`)} onChange={() => update({ reasons: value }, 'excuse')} />
        ))}
      </Group>
      {reasons.map((reason) => (
        <Group key={reason} legend={t(`policies.form.limitsOf.${reason}`)} hint={t('policies.form.reasonLimitsHint')}>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            {REASON_LIMITS.map((limit) => (
              <Field
                key={limit}
                label={t(`policies.form.reasonLimit.${limit}`)}
                hint={t(limit === 'monthly_minutes' || limit === 'daily_minutes' ? 'policies.form.durationHint' : `policies.form.reasonLimitHint.${limit}`)}
                error={error(`excuse.${reason}.${limit}`)}
              >
                {(control) => (
                  <Input
                    {...control}
                    name={`${reason}_${limit}`}
                    inputMode="numeric"
                    dir="ltr"
                    autoComplete="off"
                    value={form[reason][limit]}
                    onChange={(event) => update({ [reason]: { ...form[reason], [limit]: event.target.value } }, `excuse.${reason}.${limit}`)}
                  />
                )}
              </Field>
            ))}
          </div>
          <GroupError text={error(`excuse.${reason}`)} />
        </Group>
      ))}
      <Group legend={t('policies.form.lateness')}>
        <CheckboxField name="whole_lateness" label={t('policies.form.wholeLateness')} checked={form.whole_lateness} onChange={(whole_lateness) => update({ whole_lateness })} />
        <p className="text-xs text-muted-foreground">{t('policies.form.wholeLatenessHint')}</p>
      </Group>
    </>
  );
}

function CorrectionFields({ form, update, error }: PartProps) {
  const { t } = useScheduleTranslation();
  return (
    <Group legend={t('policies.form.correctionRules')} hint={t('policies.form.emptyIsFree')}>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('policies.form.cap')} hint={t('policies.form.capHint')} error={error('punch_correction.monthly_requests')}>
          {(control) => (
            <Input
              {...control}
              name="monthly_requests"
              inputMode="numeric"
              dir="ltr"
              autoComplete="off"
              value={form.monthly_requests}
              onChange={(event) => update({ monthly_requests: event.target.value }, 'punch_correction.monthly_requests')}
            />
          )}
        </Field>
        <Field label={t('policies.form.window')} hint={t('policies.form.windowHint')} error={error('punch_correction.submit_within_days')}>
          {(control) => (
            <Input
              {...control}
              name="submit_within_days"
              inputMode="numeric"
              dir="ltr"
              autoComplete="off"
              value={form.submit_within_days}
              onChange={(event) => update({ submit_within_days: event.target.value }, 'punch_correction.submit_within_days')}
            />
          )}
        </Field>
      </div>
    </Group>
  );
}

/**
 * A location policy (T-0242 §2): the mode as five radio cards with their effect, the channels with what each one
 * means today, the location group for LOCATION_GROUP, and the company default. Nothing here calls a place "verified".
 */
function LocationFields({ form, update, error, wasDefault }: PartProps & { wasDefault: boolean }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const groups = useApiLoad(() => punchPlacesApi.listGroups(client), [client]);
  const blocked = form.mode === 'BLOCKED';
  return (
    <>
      <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('policies.location.mode')}</legend>
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {PUNCH_LOCATION_MODES.map((mode) => (
            <label
              key={mode}
              className="flex cursor-pointer items-start gap-3 rounded-card border border-border p-3 text-sm has-checked:border-primary has-checked:bg-accent has-focus-visible:ring-2 has-focus-visible:ring-ring"
            >
              <input
                type="radio"
                name="mode"
                className="mt-0.5 size-4 accent-primary"
                checked={form.mode === mode}
                aria-labelledby={`mode-${mode}-title`}
                aria-describedby={`mode-${mode}-effect`}
                onChange={() => update({ mode }, 'punch_location')}
              />
              <span className="flex flex-col gap-1">
                <span id={`mode-${mode}-title`} className="font-medium">
                  {t(`policies.location.modes.${mode}.title`)}
                </span>
                <span id={`mode-${mode}-effect`} className="text-xs text-muted-foreground">
                  {t(`policies.location.modes.${mode}.effect`)}
                </span>
              </span>
            </label>
          ))}
        </div>
      </fieldset>
      {form.mode === 'LOCATION_GROUP' ? (
        <Field
          label={t('policies.location.group')}
          required
          hint={t('policies.location.groupHint')}
          error={error('punch_location.location_group_id')}
        >
          {(control) => (
            <Select
              {...control}
              name="location_group_id"
              value={form.location_group_id}
              onChange={(event) => update({ location_group_id: event.target.value }, 'punch_location.location_group_id')}
            >
              <option value="">
                {groups.state.status === 'loading'
                  ? t('policies.form.reading')
                  : groups.state.status === 'failed'
                    ? t('policies.location.groupsFailed')
                    : t('policies.location.chooseGroup')}
              </option>
              {groups.state.status === 'ready'
                ? groups.state.data.items.map((group) => (
                    <option key={group.id} value={group.id}>
                      {pick(group.name_ar, group.name_en)}
                    </option>
                  ))
                : null}
            </Select>
          )}
        </Field>
      ) : null}
      <Group legend={t('policies.location.channels')} hint={blocked ? t('policies.location.channelsBlocked') : t('policies.location.channelsHint')}>
        {PUNCH_CHANNELS.map((channel) => (
          <div key={channel} className="flex flex-col">
            <CheckboxField
              name="channels"
              label={t(`policies.location.channel.${channel}`)}
              disabled={blocked}
              checked={form.channels.includes(channel)}
              onChange={(on) =>
                update({ channels: on ? [...form.channels, channel] : form.channels.filter((other) => other !== channel) }, 'punch_location.channels')
              }
            />
            <p className="ps-6 text-xs text-muted-foreground">{t(`policies.location.channelNote.${channel}`)}</p>
          </div>
        ))}
        <GroupError text={error('punch_location.channels')} />
      </Group>
      {blocked ? null : (
        <Group legend={t('policies.location.keepLegend')}>
          <CheckboxField
            name="keep_outside_position"
            label={t('policies.location.keepOutside')}
            checked={form.keep_outside_position}
            onChange={(keep_outside_position) => update({ keep_outside_position }, 'punch_location')}
          />
          <p className="text-xs text-muted-foreground">{t('policies.location.keepOutsideHint')}</p>
          {form.mode === 'ANYWHERE' && form.keep_outside_position ? (
            <InlineMessage tone="warning">{t('policies.location.keepOutsideAnywhere')}</InlineMessage>
          ) : null}
          <p className="text-xs text-muted-foreground">{t('policies.location.keepOutsideNotice')}</p>
        </Group>
      )}
      <Group legend={t('policies.location.default')}>
        <CheckboxField
          name="is_default"
          label={t('policies.location.makeDefault')}
          disabled={wasDefault}
          checked={form.is_default}
          onChange={(is_default) => update({ is_default }, 'is_default')}
        />
        <p className="text-xs text-muted-foreground">{wasDefault ? t('policies.location.isDefaultHint') : t('policies.location.makeDefaultHint')}</p>
        <GroupError text={error('is_default')} />
      </Group>
    </>
  );
}
