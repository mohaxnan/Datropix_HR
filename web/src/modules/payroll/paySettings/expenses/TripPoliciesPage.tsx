import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useCallback, useRef, useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { FormDialog, TableRegion } from '@/modules/approvals/approvalsUi';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { payrollApi } from '../../payrollApi';
import type { TripPolicy, TripPolicySummary } from '../../payrollTypes';
import { Sar, moneyClasses, tdClasses, thClasses } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { TripPolicyDrawer } from './TripPolicyDrawer';
import { type ReadPolicies, readPolicy, removePolicy } from './tripPolicy';

/** The business trip policies of the company (T-0283): a card for each, and the drawer that adds and changes them. */
export function TripPoliciesPage() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.tripPolicies(client), [client]);
  const [open, setOpen] = useState<{ policy: TripPolicy | null } | null>(null);
  const [deleting, setDeleting] = useState<TripPolicySummary | null>(null);
  /** The policy whose employees are being read before its form opens. */
  const [opening, setOpening] = useState<string | null>(null);
  const [said, setSaid] = useState<{ tone: 'success' | 'warning'; text: string } | null>(null);
  const [typed, setTyped] = useState(false);
  const saidRef = useRef<HTMLDivElement>(null);
  // Here and not in the drawer: the page is still there after the drawer closed, and tidies the history of the browser.
  const guard = useLeaveGuard(typed, '/admin/settings');
  const read = useCallback<ReadPolicies>(async () => {
    const now = await callApi(() => payrollApi.tripPolicies(client));
    if (now.ok) setData(now.data);
    return now.ok ? now.data.items : null;
  }, [client, setData]);

  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const { items, may_change: mayChange } = state.data;

  function done(text: string, next: readonly TripPolicySummary[]) {
    setData({ items: [...next], may_change: mayChange });
    setSaid({ tone: 'success', text });
    setOpen(null);
    setDeleting(null);
    requestAnimationFrame(() => saidRef.current?.focus());
  }
  function start(policy: TripPolicy | null) {
    setSaid(null);
    setOpen({ policy });
  }
  async function edit({ id }: TripPolicySummary) {
    if (opening) return;
    setSaid(null);
    setOpening(id);
    const policy = await readPolicy(client, id);
    if (policy === 'gone') await read();
    setOpening(null);
    if (policy !== null && policy !== 'gone') return setOpen({ policy });
    setSaid({ tone: 'warning', text: t(`paySettings.expenses.trip.${policy === null ? 'openFailed' : 'openGone'}`) });
    requestAnimationFrame(() => saidRef.current?.focus());
  }

  return (
    <div className="flex flex-col gap-6">
      <InlineMessage>{t('paySettings.expenses.trip.later')}</InlineMessage>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-lg font-semibold">{t('paySettings.expenses.trip.policies')}</h2>
        {mayChange ? (
          <Button type="button" className="max-md:h-11" onClick={() => start(null)}>
            <PlusIcon aria-hidden="true" />
            {t('paySettings.expenses.trip.add')}
          </Button>
        ) : null}
      </div>
      {mayChange ? null : <p className="text-sm text-muted-foreground">{t('paySettings.expenses.ticket.readOnly')}</p>}
      <div ref={saidRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
      </div>
      {items.length === 0 ? (
        <p className="rounded-card border border-border bg-card px-4 py-8 text-center text-sm text-muted-foreground">{t('paySettings.expenses.trip.none')}</p>
      ) : (
        items.map((policy) => <PolicyCard key={policy.id} policy={policy} mayChange={mayChange} opening={opening === policy.id} onEdit={() => void edit(policy)} onDelete={() => setDeleting(policy)} />)
      )}
      {open ? (
        <TripPolicyDrawer
          policy={open.policy}
          policies={items}
          read={read}
          guard={guard}
          onTyped={setTyped}
          onClose={() => setOpen(null)}
          onSaved={({ employees, ...saved }) => {
            const policy = { ...saved, employee_count: employees.length };
            const there = items.some(({ id }) => id === policy.id);
            done(t('paySettings.expenses.trip.saved', { name: policy.name }), there ? items.map((one) => (one.id === policy.id ? policy : one)) : [...items, policy]);
          }}
        />
      ) : null}
      {deleting ? (
        <DeletePolicy
          policy={deleting}
          read={read}
          onClose={() => setDeleting(null)}
          onDeleted={() => done(t('paySettings.expenses.trip.deleted', { name: deleting.name }), items.filter(({ id }) => id !== deleting.id))}
        />
      ) : null}
    </div>
  );
}

function PolicyCard({ policy, mayChange, opening, onEdit, onDelete }: { policy: TripPolicySummary; mayChange: boolean; opening: boolean; onEdit: () => void; onDelete: () => void }) {
  const { t } = usePayrollTranslation();
  const { name } = policy;
  const columns = ['accommodation', 'transport', 'food', 'total'] as const;
  return (
    <SettingsCard
      id={`trip-${policy.id}`}
      title={name}
      about={t('paySettings.expenses.trip.facts', { stay: t(`paySettings.expenses.trip.stay.${policy.stay_basis}`), n: policy.employee_count })}
      action={
        mayChange ? (
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" className="max-md:h-11" aria-label={t('paySettings.expenses.trip.deleteOf', { name })} onClick={onDelete}>
              <Trash2Icon aria-hidden="true" />
              {t('paySettings.expenses.trip.delete')}
            </Button>
            <Button type="button" variant="outline" className="max-md:h-11" aria-label={t('paySettings.expenses.trip.editOf', { name })} aria-disabled={opening || undefined} onClick={onEdit}>
              <PencilIcon aria-hidden="true" />
              {t('paySettings.expenses.trip.edit')}
            </Button>
          </div>
        ) : null
      }
    >
      {policy.destinations.length > 0 ? (
        <TableRegion label={t('paySettings.expenses.trip.placesOf', { name })}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('paySettings.expenses.trip.placesOf', { name })}</caption>
            <thead className="bg-muted">
              <tr>
                <th scope="col" className={thClasses}>{t('paySettings.expenses.trip.place.city')}</th>
                <th scope="col" className={thClasses}>{t('paySettings.expenses.trip.place.days')}</th>
                {columns.map((column) => (
                  <th key={column} scope="col" className={cn(thClasses, 'text-end whitespace-nowrap')}>
                    {t(`paySettings.expenses.trip.place.${column}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {policy.destinations.map((place) => (
                <tr key={place.city_id} className="border-t border-border">
                  <th scope="row" className={`${tdClasses} min-w-28 font-medium wrap-anywhere`}>
                    {place.city_name}
                  </th>
                  <td className={`${tdClasses} whitespace-nowrap`}>{t('paySettings.expenses.trip.dayCount', { count: place.travel_days, n: place.travel_days })}</td>
                  {columns.map((column) => (
                    <td key={column} className={`${moneyClasses}${column === 'total' ? ' font-semibold' : ''}`}>
                      <Sar halalas={place[column]} unit />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      ) : (
        <p className="text-sm text-muted-foreground">{t('paySettings.expenses.trip.noPlaces')}</p>
      )}
    </SettingsCard>
  );
}

function DeletePolicy({ policy: opened, read, onClose, onDeleted }: { policy: TripPolicySummary; read: ReadPolicies; onClose: () => void; onDeleted: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  /** As it stands now: read again when somebody else was faster. */
  const [policy, setPolicy] = useState(opened);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    setNotice(null);
    const outcome = await removePolicy(client, policy, read);
    setSaving(false);
    if (outcome.kind === 'saved') onDeleted();
    else if (outcome.kind === 'refused') setFailure(outcome.failure);
    else if (outcome.kind === 'stale') {
      setPolicy(outcome.item);
      setNotice(t('paySettings.expenses.trip.deleteStale'));
    } else setNotice(t(`paySettings.items.lost.${outcome.kind === 'notSaved' ? 'notSaved' : 'unknown'}`));
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.expenses.trip.deleteTitle', { name: policy.name })}
      description={t('paySettings.expenses.trip.deleteAbout', { n: policy.employee_count })}
      saving={saving}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('paySettings.expenses.trip.delete')}
      submitVariant="destructive"
    >
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {notice}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
