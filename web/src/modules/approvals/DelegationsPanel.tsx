import { CircleCheckIcon, CircleMinusIcon, ClockIcon, UserRoundCheckIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import {
  type DelegationErrors,
  type DelegationValues,
  serverFieldErrors,
  validateDelegation,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import type { Delegation, RequestType } from './approvalsTypes';
import {
  Badge,
  FormDialog,
  LoadMore,
  Notice,
  TableRegion,
  tdClasses,
  thClasses,
  useMemberLabel,
  useMyMembershipId,
  usePick,
} from './approvalsUi';
import { MemberField, useDirectory } from './pickers';
import { usePaged } from './usePaged';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type DelegationState = 'active' | 'upcoming' | 'ended' | 'revoked';

export function delegationState(delegation: Delegation, today: string): DelegationState {
  if (delegation.revoked_at) return 'revoked';
  if (today < delegation.starts_on) return 'upcoming';
  if (today > delegation.ends_on) return 'ended';
  return 'active';
}

const STATE_LOOK = {
  active: { tone: 'success', icon: CircleCheckIcon },
  upcoming: { tone: 'info', icon: ClockIcon },
  ended: { tone: 'muted', icon: CircleMinusIcon },
  revoked: { tone: 'muted', icon: CircleMinusIcon },
} as const;

/** Delegations from or to me: list, delegate my approvals for a period, revoke. */
export function DelegationsPanel({ types }: { types: readonly RequestType[] }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const member = useMemberLabel();
  const pick = usePick();
  const permissions = usePermissions();
  const list = usePaged((cursor) => approvalsApi.listDelegations(client, { cursor }), [client]);
  const [adding, setAdding] = useState(false);
  const [revoking, setRevoking] = useState<Delegation | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canDelegate = permissions.can(PERMISSION.approvalsDelegateOwn);

  const typeName = (id: string | null) => {
    if (!id) return t('delegations.allTypes');
    const type = types.find((candidate) => candidate.id === id);
    return type ? pick(type.name_ar, type.name_en) : t('form.notFound');
  };

  return (
    <section aria-labelledby="delegations-title">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h2 id="delegations-title" className="text-lg font-semibold">
            {t('delegations.title')}
          </h2>
          <p className="max-w-prose text-sm text-muted-foreground">{t('delegations.description')}</p>
        </div>
        {canDelegate ? (
          <Button type="button" onClick={() => setAdding(true)}>
            {t('delegations.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={UserRoundCheckIcon} title={t('delegations.emptyTitle')} description={t('delegations.empty')} headingLevel={3} />
      ) : (
        <TableRegion label={t('delegations.caption')}>
          <table className="stack-table w-full text-sm">
            <caption className="sr-only">{t('delegations.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('delegations.col.from')}</th>
                <th scope="col" className={thClasses}>{t('delegations.col.to')}</th>
                <th scope="col" className={thClasses}>{t('delegations.col.type')}</th>
                <th scope="col" className={thClasses}>{t('delegations.col.period')}</th>
                <th scope="col" className={thClasses}>{t('delegations.col.state')}</th>
                <th scope="col" className={thClasses}>{t('delegations.col.actions')}</th>
              </tr>
            </thead>
            <tbody>
              {list.items.map((delegation) => {
                const state = delegationState(delegation, today);
                const look = STATE_LOOK[state];
                const to = member(delegation.to_membership_id, delegation.to_employee);
                return (
                  <tr key={delegation.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>{member(delegation.from_membership_id, delegation.from_employee)}</th>
                    <td data-label={t('delegations.col.to')} className={tdClasses}>{to}</td>
                    <td data-label={t('delegations.col.type')} className={tdClasses}>{typeName(delegation.request_type_id)}</td>
                    <td data-label={t('delegations.col.period')} className={tdClasses}>
                      {dates.civil(delegation.starts_on)} – {dates.civil(delegation.ends_on)}
                    </td>
                    <td data-label={t('delegations.col.state')} className={tdClasses}>
                      <Badge tone={look.tone} icon={look.icon}>
                        {t(`delegations.${state}`)}
                      </Badge>
                    </td>
                    <td className={tdClasses}>
                      {state === 'active' || state === 'upcoming' ? (
                        <Button
                          type="button"
                          size="sm"
                          variant="outline"
                          aria-label={t('delegations.revokeRow', { to })}
                          onClick={() => setRevoking(delegation)}
                        >
                          {t('delegations.revoke')}
                        </Button>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {adding ? (
        <DelegationDialog
          types={types}
          onClose={() => setAdding(false)}
          onSaved={(saved) => {
            setAdding(false);
            setNotice(t('delegations.created'));
            list.update((items) => [saved, ...items]);
          }}
        />
      ) : null}
      {revoking ? (
        <RevokeDialog
          delegation={revoking}
          onClose={() => setRevoking(null)}
          onRevoked={(saved) => {
            setRevoking(null);
            setNotice(t('delegations.revoked_ok'));
            list.update((items) => items.map((item) => (item.id === saved.id ? saved : item)));
          }}
        />
      ) : null}
    </section>
  );
}

function DelegationDialog({
  types,
  onClose,
  onSaved,
}: {
  types: readonly RequestType[];
  onClose: () => void;
  onSaved: (delegation: Delegation) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const me = useMyMembershipId();
  const today = useTodayCivilDate();
  const { members } = useDirectory();
  const [values, setValues] = useState<DelegationValues>({ to_membership_id: '', request_type_id: '', starts_on: today, ends_on: today });
  const [errors, setErrors] = useState<DelegationErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: keyof DelegationValues) => (value: string) => {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateDelegation(values, me);
    setErrors(found);
    if (Object.values(found).some(Boolean)) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.createDelegation(client, {
        to_membership_id: values.to_membership_id.trim().toLowerCase(),
        request_type_id: values.request_type_id || null,
        starts_on: values.starts_on,
        ends_on: values.ends_on,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = serverFieldErrors(
      outcome.failure.details,
      ['to_membership_id', 'request_type_id', 'starts_on', 'ends_on'] as const,
      { 'ends_on:OUT_OF_RANGE': 'approvals:delegations.tooLong' },
    );
    setErrors(server);
    setFailure(outcome.failure);
    return Object.values(server).some(Boolean);
  }

  const error = (field: keyof DelegationValues) => (errors[field] ? t(errors[field]!) : undefined);
  return (
    <FormDialog
      title={t('delegations.formTitle')}
      description={t('delegations.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <MemberField
        name="to_membership_id"
        label={t('delegations.to')}
        value={values.to_membership_id}
        onChange={set('to_membership_id')}
        members={members}
        exclude={me}
        required
        error={error('to_membership_id')}
      />
      <Field label={t('delegations.type')} error={error('request_type_id')}>
        {(control) => (
          <Select {...control} name="request_type_id" value={values.request_type_id} onChange={(e) => set('request_type_id')(e.target.value)}>
            <option value="">{t('delegations.allTypes')}</option>
            {types.map((type) => (
              <option key={type.id} value={type.id}>
                {pick(type.name_ar, type.name_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('delegations.startsOn')} required error={error('starts_on')}>
          {(control) => (
            <Input {...control} type="date" name="starts_on" value={values.starts_on} onChange={(e) => set('starts_on')(e.target.value)} />
          )}
        </Field>
        <Field label={t('delegations.endsOn')} required error={error('ends_on')}>
          {(control) => (
            <Input {...control} type="date" name="ends_on" value={values.ends_on} onChange={(e) => set('ends_on')(e.target.value)} />
          )}
        </Field>
      </div>
    </FormDialog>
  );
}

function RevokeDialog({
  delegation,
  onClose,
  onRevoked,
}: {
  delegation: Delegation;
  onClose: () => void;
  onRevoked: (delegation: Delegation) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.revokeDelegation(client, delegation.id));
    setSaving(false);
    if (outcome.ok) onRevoked(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('delegations.revokeTitle')}
      description={t('delegations.revokeConfirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('delegations.revoke')}
      submitVariant="destructive"
    />
  );
}
