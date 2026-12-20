import {
  ArchiveRestoreIcon,
  ArrowDownIcon,
  ArrowUpIcon,
  AsteriskIcon,
  BriefcaseIcon,
  LockIcon,
  PencilIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  UserRoundIcon,
} from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '../FormDialog';
import { Badge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { FieldDialog } from './FieldDialog';
import { fieldsApi } from './fieldsApi';
import { type CustomField, fieldFormValues, mayDefine, movePlan, toFieldUpdate } from './fieldsModel';

type Editing = { kind: 'form'; field: CustomField | null } | { kind: 'remove'; field: CustomField } | null;
type Notice = { tone: 'success' | 'warning'; text: string } | null;

const isStale = (failure: ApiFailure) => failure.details.some((detail) => detail.code === 'STALE_VERSION');

/** `/people/fields` — the company's own employee fields (T-0238): add, change, order, remove (archive), restore. */
export function FieldsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { state, reload } = useApiLoad(() => fieldsApi.list(client, true), [client]);
  const [editing, setEditing] = useState<Editing>(null);
  const [notice, setNotice] = useState<Notice>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);
  const fields = state.status === 'ready' ? state.data.items : [];
  const active = fields.filter((field) => !field.archived);
  const archived = fields.filter((field) => field.archived);

  function done(text: string, tone: 'success' | 'warning' = 'success') {
    setEditing(null);
    setFailure(null);
    setNotice({ tone, text });
    reload();
  }
  const stale = () => done(t('fields.stale'), 'warning');

  /** Each step is its own call with the version that was read; a version that moved on stops the rest. */
  async function run(steps: ReadonlyArray<() => Promise<{ ok: boolean; failure?: ApiFailure }>>, success: string) {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    setFailure(null);
    for (const step of steps) {
      const outcome = await step();
      if (!outcome.ok) {
        setBusy(false);
        if (outcome.failure && isStale(outcome.failure)) stale();
        else {
          setFailure(outcome.failure ?? null);
          reload();
        }
        return;
      }
    }
    setBusy(false);
    done(success);
  }

  function move(field: CustomField, step: 1 | -1) {
    const plan = movePlan(active, field.id, step);
    if (plan.some(({ field: one }) => !mayDefine(one.category, can))) {
      setFailure(null);
      setNotice({ tone: 'warning', text: t('fields.moveBlocked') });
      return;
    }
    void run(
      plan.map(({ field: one, position }) => async () => {
        const outcome = await callApi(() => fieldsApi.update(client, one.id, toFieldUpdate(fieldFormValues(one), one, position)));
        return outcome.ok ? { ok: true } : { ok: false, failure: outcome.failure };
      }),
      t('fields.moved'),
    );
  }

  function restore(field: CustomField) {
    void run(
      [
        async () => {
          const outcome = await callApi(() => fieldsApi.restore(client, field.id, field.version));
          return outcome.ok ? { ok: true } : { ok: false, failure: outcome.failure };
        },
      ],
      t('fields.restore.done'),
    );
  }

  const add = (
    <Button onClick={() => setEditing({ kind: 'form', field: null })}>
      <SlidersHorizontalIcon aria-hidden="true" />
      {t('fields.add')}
    </Button>
  );
  return (
    <>
      <PageHeader title={t('fields.title')} subtitle={t('fields.subtitle')} actions={mayWrite && active.length > 0 ? add : null} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone={notice.tone} className="mb-4">
            {notice.text}
          </InlineMessage>
        ) : null}
      </div>
      {failure ? (
        <div className="mb-4">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <div className="flex flex-col gap-8">
          {active.length === 0 ? (
            <EmptyState
              icon={SlidersHorizontalIcon}
              title={t('fields.emptyTitle')}
              description={mayWrite ? t('fields.empty') : t('fields.emptyReadOnly')}
              action={mayWrite ? add : null}
            />
          ) : (
            <ol aria-label={t('fields.listLabel')} aria-busy={busy} className="flex flex-col gap-3">
              {active.map((field, index) => (
                <FieldItem
                  key={field.id}
                  field={field}
                  actions={
                    mayWrite ? (
                      mayDefine(field.category, can) ? (
                        <FieldActions
                          field={field}
                          busy={busy}
                          first={index === 0}
                          last={index === active.length - 1}
                          onEdit={() => setEditing({ kind: 'form', field })}
                          onRemove={() => setEditing({ kind: 'remove', field })}
                          onMove={(step) => move(field, step)}
                        />
                      ) : (
                        <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                          <LockIcon className="size-3.5 shrink-0" aria-hidden="true" />
                          {t('fields.personalLocked')}
                        </p>
                      )
                    ) : null
                  }
                />
              ))}
            </ol>
          )}
          {archived.length > 0 ? (
            <section aria-labelledby="archived-fields" className="flex flex-col gap-3">
              <div className="flex flex-col gap-1">
                <h2 id="archived-fields" className="text-base font-semibold">
                  {t('fields.archivedTitle')}
                </h2>
                <p className="text-sm text-muted-foreground">{t('fields.archivedAbout')}</p>
              </div>
              <ul className="flex flex-col gap-3">
                {archived.map((field) => (
                  <FieldItem
                    key={field.id}
                    field={field}
                    level={3}
                    actions={
                      mayWrite && mayDefine(field.category, can) ? (
                        <Button variant="ghost" size="sm" aria-disabled={busy} onClick={() => restore(field)}>
                          <ArchiveRestoreIcon aria-hidden="true" />
                          {t('fields.restore.action')} <FieldName field={field} />
                        </Button>
                      ) : null
                    }
                  />
                ))}
              </ul>
            </section>
          ) : null}
        </div>
      )}
      {editing?.kind === 'form' ? (
        <FieldDialog
          field={editing.field}
          others={fields.filter((field) => field.id !== editing.field?.id)}
          onClose={() => setEditing(null)}
          onSaved={() => done(t(editing.field ? 'fields.saved' : 'fields.created'))}
          onStale={stale}
        />
      ) : editing?.kind === 'remove' ? (
        <RemoveDialog
          field={editing.field}
          onClose={() => setEditing(null)}
          onDone={(result) => done(t(result === 'DELETED' ? 'fields.remove.deleted' : 'fields.remove.archived'))}
          onStale={stale}
        />
      ) : null}
    </>
  );
}

/** The field's name for a screen reader, after a verb that is the same on every line. */
function FieldName({ field }: { field: CustomField }) {
  const { pick } = useBilingual();
  return <span className="sr-only">{pick(field.label_ar, field.label_en)}</span>;
}

function FieldItem({ field, actions, level = 2 }: { field: CustomField; actions: ReactNode; level?: 2 | 3 }) {
  const { t } = usePeopleTranslation();
  const { pick, other, otherLang, locale } = useBilingual();
  const personal = field.category === 'PERSONAL';
  const Heading = level === 2 ? 'h2' : 'h3';
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-0.5">
          <Heading className="text-base font-semibold">{pick(field.label_ar, field.label_en)}</Heading>
          <bdi lang={otherLang} className="self-start text-xs text-muted-foreground">
            {other(field.label_ar, field.label_en)}
          </bdi>
        </div>
        <div className="flex flex-wrap gap-1.5">
          <Badge tone="muted" icon={SlidersHorizontalIcon}>
            {t(`fields.type.${field.field_type}`)}
          </Badge>
          <Badge tone={personal ? 'warning' : 'info'} icon={personal ? UserRoundIcon : BriefcaseIcon}>
            {t(`fields.category.${field.category}`)}
          </Badge>
          {field.required ? (
            <Badge tone="muted" icon={AsteriskIcon}>
              {t('fields.required')}
            </Badge>
          ) : null}
        </div>
      </div>
      {field.options.length > 0 ? (
        <p className="text-sm">
          {t('fields.optionsList', { list: field.options.map((option) => pick(option.label_ar, option.label_en)).join(locale === 'ar' ? '، ' : ', ') })}
        </p>
      ) : null}
      {/* null = the count is closed to this reader (a personal field): nothing is said, not "0". */}
      {field.value_count != null ? <p className="text-sm text-muted-foreground">{t('fields.valueCount', { n: field.value_count })}</p> : null}
      {actions}
    </li>
  );
}

function FieldActions({
  field,
  busy,
  first,
  last,
  onEdit,
  onRemove,
  onMove,
}: {
  field: CustomField;
  busy: boolean;
  first: boolean;
  last: boolean;
  onEdit: () => void;
  onRemove: () => void;
  onMove: (step: 1 | -1) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const name = pick(field.label_ar, field.label_en);
  return (
    <div className="flex flex-wrap gap-1">
      <Button variant="ghost" size="sm" onClick={onEdit}>
        <PencilIcon aria-hidden="true" />
        {t('common.edit')} <FieldName field={field} />
      </Button>
      <Button variant="ghost" size="sm" disabled={first || busy} aria-label={t('fields.moveUp', { name })} onClick={() => onMove(-1)}>
        <ArrowUpIcon aria-hidden="true" />
      </Button>
      <Button variant="ghost" size="sm" disabled={last || busy} aria-label={t('fields.moveDown', { name })} onClick={() => onMove(1)}>
        <ArrowDownIcon aria-hidden="true" />
      </Button>
      <Button variant="ghost" size="sm" onClick={onRemove}>
        <Trash2Icon aria-hidden="true" />
        {t('fields.remove.action')} <FieldName field={field} />
      </Button>
    </div>
  );
}

/** Removing deletes a field nobody filled in; one with values is archived, never lost. */
function RemoveDialog({
  field,
  onClose,
  onDone,
  onStale,
}: {
  field: CustomField;
  onClose: () => void;
  onDone: (result: 'DELETED' | 'ARCHIVED') => void;
  onStale: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => fieldsApi.remove(client, field.id, field.version));
    setSaving(false);
    if (outcome.ok) onDone(outcome.data.result);
    else if (isStale(outcome.failure)) onStale();
    else setFailure(outcome.failure);
    return false;
  }
  const count = field.value_count;
  return (
    <FormDialog
      title={t('fields.remove.title', { name: pick(field.label_ar, field.label_en) })}
      description={count == null ? t('fields.remove.unknown') : count === 0 ? t('fields.remove.none') : t('fields.remove.some', { n: count })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('fields.remove.action')}
      submitVariant={count === 0 ? 'destructive' : 'default'}
    />
  );
}
