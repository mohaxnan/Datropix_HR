import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from './payrollApi';
import type { CompanyEntryName, EntryNameJoinPreview, EntryNamesJoined } from './payrollTypes';
import { RunStatusBadge, useLegalEntities } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** What the dialog shows of a name, wherever the list came from. */
type JoinName = Pick<CompanyEntryName, 'code' | 'name_ar' | 'name_en'>;

/** No answer, or one that does not say whether the names were joined. */
const isUnsure = (failure: ApiFailure) => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);
/** One of the two names is another one by now: joined, stopped or gone. */
const NAME_CHANGED = ['NAME_JOINED', 'NAME_STOPPED', 'NOT_FOUND'];
const nameChanged = (failure: ApiFailure) => failure.code === 'NOT_FOUND' || failure.details.some(({ code }) => NAME_CHANGED.includes(code));

/**
 * Two names that mean the same become one (T-0170, D14 to D18). It cannot be undone, so: choose the name that
 * stays, look at what would happen, then confirm exactly that.
 */
export function JoinNamesDialog({
  name,
  others,
  chosen = '',
  onClose,
  onJoined,
  onOutdated,
}: {
  /** The name that goes. */
  name: JoinName;
  /** The names it can go into: of the same kind and in use. */
  others: readonly JoinName[];
  /** `code` of the one that is already meant. */
  chosen?: string;
  onClose: () => void;
  onJoined: (result: EntryNamesJoined) => void;
  /** One of the names changed elsewhere: the list behind is read again. */
  onOutdated: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [into, setInto] = useState(chosen);
  const [missing, setMissing] = useState(false);
  /** Null while nothing is chosen. */
  const preview = useApiLoad<EntryNameJoinPreview | null>(
    () => (into ? payrollApi.previewNameJoin(client, name.code, into) : Promise.resolve({ data: null, response: new Response() })),
    [client, name.code, into],
  );
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The effect was another one than the one shown; it was read again. */
  const [changed, setChanged] = useState(false);
  const [unsure, setUnsure] = useState(false);
  const shown = preview.state.status === 'ready' ? preview.state.data : null;
  const refused = failure ?? (preview.state.status === 'failed' ? preview.state.failure : null);
  const outdated = refused !== null && nameChanged(refused);

  async function submit() {
    if (!into) {
      setMissing(true);
      return true;
    }
    if (!shown) return false;
    setSaving(true);
    setFailure(null);
    setChanged(false);
    const outcome = await callApi(() => payrollApi.joinNames(client, name.code, { into, check: shown.check }));
    if (outcome.ok) {
      onJoined(outcome.data);
      return false;
    }
    setSaving(false);
    if (outcome.failure.details.some(({ code }) => code === 'CHANGED')) {
      setUnsure(false);
      setChanged(true);
      preview.reload();
      return false;
    }
    setUnsure(isUnsure(outcome.failure));
    setFailure(isUnsure(outcome.failure) ? null : outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('join.title', { name: name.name_ar })}
      description={t('join.about')}
      saving={saving}
      failure={outdated ? null : failure}
      hasErrors={missing}
      // After a lost answer the names may be one by now.
      onClose={() => (outdated || unsure ? onOutdated() : onClose())}
      onSubmit={submit}
      submitLabel={t('join.confirm')}
      submitVariant="destructive"
      dismissLabel={t('join.cancel')}
      hideSubmit={outdated || (into !== '' && !shown)}
      stickyActions
    >
      <Field label={t('join.into')} hint={t('join.intoHint')} required error={missing ? t('form.required') : undefined}>
        {(control) => (
          <Select
            {...control}
            name="into"
            value={into}
            disabled={saving}
            onChange={({ target }) => {
              setInto(target.value);
              setMissing(false);
              setChanged(false);
              setFailure(null);
              setUnsure(false);
            }}
          >
            <option value="">{t('join.choose')}</option>
            {others.map((other) => (
              <option key={other.code} value={other.code}>
                {other.name_ar}
                {other.name_en ? ` (${other.name_en})` : ''}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {changed ? (
        <InlineMessage tone="warning" role="alert">
          {t('join.changed')}
        </InlineMessage>
      ) : null}
      {unsure && !saving ? (
        <InlineMessage tone="warning" role="alert">
          {t('join.unsure')}
        </InlineMessage>
      ) : null}
      {outdated ? (
        <InlineMessage tone="warning" role="alert">
          {t('join.outdated')}
        </InlineMessage>
      ) : !into ? null : preview.state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : preview.state.status === 'failed' ? (
        <ApiFailureState failure={preview.state.failure} onRetry={preview.reload} headingLevel={3} />
      ) : shown ? (
        <Preview preview={shown} />
      ) : null}
    </FormDialog>
  );
}

/** What the server would do now: what moves, what stays, whom to look at, and that there is no way back. */
function Preview({ preview: { from, into, moving_entries, staying_entries, runs } }: { preview: EntryNameJoinPreview }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const entities = useLegalEntities();
  const again = runs.filter((run) => run.moves && run.status === 'CALCULATED').length;
  const both = runs.some((run) => run.employees_with_both > 0);
  const basis = (name: CompanyEntryName) => (name.legal_basis ? t(`basis.name.${name.legal_basis}`) : t('basis.missing'));
  return (
    <section aria-label={t('join.preview')} className="flex flex-col gap-3 text-sm">
      <dl className="flex flex-col gap-2 rounded-card border border-border bg-muted p-3">
        <div>
          <dt className="font-semibold">{t('names.changes')}</dt>
          <dd>{t('join.moves', { n: moving_entries, name: into.name_ar })}</dd>
          <dd>{t('join.offered', { from: from.name_ar, into: into.name_ar })}</dd>
          {again > 0 ? <dd>{t('join.again', { n: again })}</dd> : null}
        </div>
        <div>
          <dt className="font-semibold">{t('names.keeps')}</dt>
          <dd>{t('join.stays', { n: staying_entries, name: from.name_ar })}</dd>
          <dd>{t('join.amounts')}</dd>
        </div>
      </dl>
      {runs.length > 0 ? (
        <div>
          <h3 className="mb-1 font-semibold">{t('join.runs')}</h3>
          <ul aria-label={t('join.runs')} className="divide-y divide-border rounded-card border border-border">
            {runs.map((run) => (
              <li key={run.run_id} className="flex flex-col gap-1 px-3 py-2">
                <span className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                  <span>
                    {monthLabel(run.month)} · {entities.name(run.legal_entity_id)}
                  </span>
                  <RunStatusBadge status={run.status} />
                </span>
                <span className="text-muted-foreground">{t(run.moves ? 'join.runMoves' : 'join.runStays', { n: run.entry_count })}</span>
                {run.employees_with_both > 0 ? <span className="text-warning-fg">{t('join.both', { n: run.employees_with_both })}</span> : null}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {both ? <p>{t('join.bothHelp')}</p> : null}
      {from.kind === 'DEDUCTION' && (from.legal_basis || into.legal_basis) ? (
        <p>
          {t('join.basis', { basis: basis(into) })}{' '}
          {from.legal_basis && from.legal_basis !== into.legal_basis ? t('join.basisLeft', { name: from.name_ar, basis: basis(from) }) : null}
        </p>
      ) : null}
      <InlineMessage tone="warning">
        <p className="font-semibold">{t('join.forever')}</p>
        <p>{t('join.foreverWhy')}</p>
      </InlineMessage>
    </section>
  );
}
