import { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { monthOf } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payGroupsApi } from './payGroups/payGroupsApi';
import { type PayGroup, groupIsOff, hasGroupChoice, hasLaterRun, openGroupsOf, unrunMonthRefusal } from './payGroups/payGroupsModel';
import { useGroupName } from './payGroups/PayGroupUi';
import { isMonth } from './paths';
import { payrollApi } from './payrollApi';
import type { PayrollRun, RunStatus } from './payrollTypes';
import { monthOrderRefusal } from './skip/skipModel';
import { trialRefusalOf } from './trial/trialModel';
import { usePayrollTranslation } from './usePayrollTranslation';

/** The statuses a 409 detail may name (its code is the status of the run in the way). */
const KNOWN_STATUSES: readonly RunStatus[] = ['DRAFT', 'CALCULATED', 'REVIEWED', 'APPROVED', 'LOCKED', 'SKIPPED'];
const isRunStatus = (code: string): code is RunStatus => (KNOWN_STATUSES as readonly string[]).includes(code);

/** A sent run in the way cannot be skipped (WAS_SENT): only its approval and lock lead on (u831-4). */
function monthOrderKey(order: NonNullable<ReturnType<typeof monthOrderRefusal>>): string {
  if (order.kind === 'earlier') return 'runs.error.earlier';
  return order.status === 'REVIEWED' || order.status === 'APPROVED' ? 'runs.error.previousSent' : 'runs.error.previous';
}

/** A new run, or a trial run, of one legal entity (or pay group) and month; every refusal of the server in its own words. */
export function NewRunDialog({
  trial,
  entities,
  byGroup = false,
  defaultEntity,
  defaultMonth,
  groups,
  defaultGroup,
  lockedGroups,
  onTrialRefused,
  heldByTrial,
  onClose,
  onCreated,
}: {
  /** A trial run (T-0244 S9): calculated and exported, never sent; it holds the month until it is deleted. */
  trial: boolean;
  /** The server says this entity (this pay group, when one was chosen) locked a run already: no trial run for it. */
  onTrialRefused: (entityOrGroupId: string) => void;
  /** Pay groups known to have locked a run: not offered for a trial run. */
  lockedGroups: ReadonlySet<string>;
  /** A trial run of the list holds this month of the entity (of the group, when one is chosen): it must be deleted before the real run (T-0244 S9). */
  heldByTrial: (entityId: string, month: string, groupId: string | null) => boolean;
  /** The company's pay groups (T-0250 S1): the group is asked for only where the entity has one besides its default group. */
  groups: readonly PayGroup[];
  /** The group the list is filtered by, offered first. */
  defaultGroup: string | null;
  entities: ReadonlyArray<{ id: string; name: string }>;
  /** The reader may start runs of these groups only: he chooses among them, and the run is asked for by its group. */
  byGroup?: boolean;
  defaultEntity: string;
  /** Null: this month. */
  defaultMonth: string | null;
  onClose: () => void;
  onCreated: (run: Pick<PayrollRun, 'id'>) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const [chosenEntity, setEntityId] = useState(defaultEntity);
  const [month, setMonth] = useState(() => defaultMonth ?? monthOf(today));
  const [groupId, setGroupId] = useState(defaultGroup ?? '');
  const groupName = useGroupName();
  const [errors, setErrors] = useState<{ entity?: string; month?: string; group?: string }>({});
  // Hidden while the entity has its default group only: the run is then made as it always was.
  const open = byGroup ? groups.filter(({ active }) => active) : chosenEntity && hasGroupChoice(groups, chosenEntity) ? openGroupsOf(groups, chosenEntity) : [];
  const offered = open.filter(({ id }) => !trial || !lockedGroups.has(id));
  /** The group of the new run: the chosen one, else the default group. Null = no choice was offered. */
  const chosenGroup = offered.find(({ id }) => id === groupId) ?? offered.find((item) => item.is_default) ?? offered[0] ?? null;
  const entityId = byGroup ? (chosenGroup?.legal_entity_id ?? '') : chosenEntity;
  /** The month is out of order (T-0244 S5): which month is in the way, and its status. */
  const [order, setOrder] = useState<ReturnType<typeof monthOrderRefusal>>(null);
  /** The group has people from an earlier month it never ran (409 MEMBER_MONTH_UNRUN): that month, to be run first. */
  const [unrunMonth, setUnrunMonth] = useState<string | null>(null);
  /** That month may be created: the group has no run of a later month, for which the server would refuse it. */
  const [unrunOpen, setUnrunOpen] = useState(false);
  const monthInput = useRef<HTMLInputElement>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  /** Has the group of the new run a live run after `ofMonth`? Null = not known. */
  async function laterRunThan(ofMonth: string): Promise<boolean | null> {
    const group = chosenGroup ?? groups.find((item) => item.legal_entity_id === entityId && item.is_default);
    if (!group) return null;
    // Newest month first, so the first page answers it.
    const runs = await callApi(() => payrollApi.listRuns(client, { pay_group_id: group.id }));
    return runs.ok ? hasLaterRun(runs.data.items, ofMonth) : null;
  }

  async function submit() {
    const next: typeof errors = {};
    if (!entityId) next.entity = 'form.required';
    if (!isMonth(month)) next.month = 'form.required';
    else if (month > monthOf(today)) next.month = 'runs.error.future';
    setErrors(next);
    setOrder(null);
    setUnrunMonth(null);
    if (Object.keys(next).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const body = { legal_entity_id: entityId, month };
    // The default group's run is the run of the legal entity, made as before; another group's run names its group.
    const ofGroup = chosenGroup && (byGroup || !chosenGroup.is_default) ? chosenGroup.id : null;
    const outcome: CallOutcome<Pick<PayrollRun, 'id'>> = ofGroup
      ? await callApi(() => payGroupsApi.createRun(client, ofGroup, { month, is_trial: trial }))
      : await callApi(() => (trial ? payrollApi.createTrialRun(client, body) : payrollApi.createRun(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    if (trialRefusalOf(outcome.failure) === 'LIVE_RUN_LOCKED') {
      setErrors(chosenGroup ? { group: 'groups.run.trialLocked' } : { entity: 'trial.err.LIVE_RUN_LOCKED' });
      onTrialRefused(chosenGroup?.id ?? entityId);
      return true;
    }
    if (groupIsOff(outcome.failure)) {
      setErrors({ group: 'groups.run.off' });
      return true;
    }
    // Where groups are offered, the month order and the one run per month are the group's, and the sentence says so.
    const ofGroupKey = (key: string) => (chosenGroup ? key.replace('runs.error.', 'groups.run.') : key);
    const unrun = unrunMonthRefusal(outcome.failure);
    if (unrun) {
      // Not known (the read failed) offers nothing: the sentence alone is always true.
      setSaving(true);
      const later = unrun.month ? await laterRunThan(unrun.month) : null;
      setSaving(false);
      setUnrunMonth(unrun.month);
      setUnrunOpen(later === false);
      const key = !unrun.month ? 'memberMonthUnrunNoMonth' : later ? 'memberMonthLaterRun' : 'memberMonthUnrun';
      setErrors({ month: ofGroupKey(`runs.error.${key}`) });
      return true;
    }
    const outOfOrder = monthOrderRefusal(outcome.failure);
    if (outOfOrder) {
      setOrder(outOfOrder);
      setErrors({ month: ofGroupKey(monthOrderKey(outOfOrder)) });
      return true;
    }
    if (outcome.failure.code === 'CONFLICT' || outcome.failure.details.some((detail) => detail.code === 'DUPLICATE')) {
      setErrors({ month: trial ? 'trial.err.monthTaken' : heldByTrial(entityId, month, chosenGroup?.id ?? null) ? 'trial.err.monthHeld' : ofGroupKey('runs.error.exists') });
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t(trial ? 'trial.newTitle' : 'runs.newTitle')}
      description={t(trial ? 'trial.newHint' : 'runs.newHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(trial ? 'trial.create' : 'runs.create')}
    >
      {trial ? (
        <InlineMessage tone="warning">
          <ul className="list-disc ps-5">
            <li>{t('trial.point.never')}</li>
            <li>{t('trial.point.slot')}</li>
            <li>{t('trial.point.firstLock')}</li>
          </ul>
        </InlineMessage>
      ) : null}
      {byGroup ? null : (
        <Field label={t('runs.entity')} required error={errors.entity ? t(errors.entity) : undefined}>
          {(control) => (
            <Select {...control} value={entityId} onChange={(event) => {
                setEntityId(event.target.value);
                // Another entity may have no run in this month yet.
                setErrors({});
              }}
            >
              <option value="">{t('runs.pickEntity')}</option>
              {entities.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      {offered.length > 0 ? (
        <Field label={t('groups.run.group')} required hint={t('groups.run.groupHint')} error={errors.group ? t(errors.group) : undefined}>
          {(control) => (
            <Select
              {...control}
              name="pay_group_id"
              value={chosenGroup?.id ?? ''}
              onChange={(event) => {
                setGroupId(event.target.value);
                // Another group may have no run in this month yet.
                setErrors({});
              }}
            >
              {offered.map((item) => (
                <option key={item.id} value={item.id}>
                  {groupName(item)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <Field
        label={t('runs.month')}
        required
        error={
          errors.month
            ? t(errors.month, {
                month: unrunMonth
                  ? monthLabel(unrunMonth)
                  : order?.month
                    ? monthLabel(order.month)
                    : t(order?.kind === 'earlier' ? 'runs.error.laterMonth' : 'runs.error.earlierMonth'),
                status: order?.status && isRunStatus(order.status) ? t(`status.${order.status}`) : t('runs.error.notClosed'),
              })
            : undefined
        }
      >
        {(control) => (
          <Input
            {...control}
            ref={monthInput}
            type="month"
            value={month}
            max={monthOf(today)}
            onChange={(event) => {
              setMonth(event.target.value);
              setUnrunMonth(null);
              setErrors(({ entity }) => (entity ? { entity } : {}));
            }}
          />
        )}
      </Field>
      {unrunMonth && unrunOpen && errors.month ? (
        // The next step, one press away: the month that must be run first.
        <div>
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11 max-md:w-full"
            onClick={() => {
              setMonth(unrunMonth);
              setUnrunMonth(null);
              setErrors({});
              monthInput.current?.focus();
            }}
          >
            {t('groups.run.pickUnrunMonth', { month: monthLabel(unrunMonth) })}
          </Button>
        </div>
      ) : null}
    </FormDialog>
  );
}
