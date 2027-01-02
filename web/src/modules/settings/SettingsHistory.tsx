import type { Schemas } from '@datropix/api-client';
import { useEffect, useId, useMemo, useState } from 'react';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { type LeaveTypeNames, formatSettingValue } from './SettingControl';
import { i18nKeyOf } from './settingsModel';

type AuditEvent = Schemas['AuditEventView'];

/** Audit entity type of a company setting change (tenancy `update_settings`). */
const SETTING_ENTITY = 'tenant_setting';
const PAGE_SIZE = 100;

/** One row of the history: the key an event is about, with its before/after values. */
export interface HistoryRow {
  readonly id: string;
  readonly key: string;
  readonly at: string;
  readonly event: AuditEvent;
  readonly before: unknown;
  readonly after: unknown;
}

/** Events about `keys` only (each settings event carries `{key: value}` in before/after). */
export function historyRows(events: readonly AuditEvent[], keys: ReadonlySet<string>): HistoryRow[] {
  const rows: HistoryRow[] = [];
  for (const event of events) {
    const before = (event.before ?? {}) as Record<string, unknown>;
    const after = (event.after ?? {}) as Record<string, unknown>;
    for (const key of new Set([...Object.keys(before), ...Object.keys(after)])) {
      if (!keys.has(key)) continue;
      rows.push({ id: `${event.id}:${key}`, key, at: event.occurred_at, event, before: before[key], after: after[key] });
    }
  }
  return rows;
}

/** A history that the log keeps under another type than the settings of the company. */
export interface HistorySource {
  entityType: string;
  /** The event with the values by setting key; null = about something else. */
  read: (event: AuditEvent) => AuditEvent | null;
  /** What stands for a value that is not set. */
  unset: string;
}

type Load =
  | { status: 'idle' | 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; events: AuditEvent[]; cursor: string | null; more: boolean };

/**
 * [سجل التغييرات] (spec 08 §2.2): audit events of this section's keys, newest first, before → after,
 * filter by setting. Reading the log needs `platform.audit.read`; without it the drawer says so.
 */
export function SettingsHistory({
  open,
  onOpenChange,
  keys,
  leaveTypes,
  source,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  keys: readonly string[];
  leaveTypes?: LeaveTypeNames | null;
  source?: HistorySource;
}) {
  const { t, i18n } = useAdminTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const filterId = useId();
  const [load, setLoad] = useState<Load>({ status: 'idle' });
  const [filter, setFilter] = useState('');
  // «عرض تغييرات أقدم»: a failure is said, never ignored (the rows already shown stay).
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const keySet = useMemo(() => new Set(keys), [keys]);
  const entityType = source?.entityType ?? SETTING_ENTITY;

  async function fetchPage(cursor: string | null) {
    return callApi(() =>
      client.GET('/v1/audit/events', {
        params: { query: { entity_type: entityType, limit: PAGE_SIZE, ...(cursor ? { cursor } : {}) } },
      }),
    );
  }

  useEffect(() => {
    if (!open) return;
    let active = true;
    setLoad({ status: 'loading' });
    setMoreFailure(null);
    void fetchPage(null).then((outcome) => {
      if (!active) return;
      setLoad(
        outcome.ok
          ? {
              status: 'ready',
              events: outcome.data.items,
              cursor: outcome.data.page.next_cursor ?? null,
              more: Boolean(outcome.data.page.next_cursor),
            }
          : { status: 'failed', failure: outcome.failure },
      );
    });
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reload each time the drawer opens
  }, [open, client, entityType]);

  async function loadMore() {
    if (load.status !== 'ready' || !load.cursor) return;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() =>
      client.GET('/v1/audit/events', {
        params: { query: { entity_type: entityType, limit: PAGE_SIZE, cursor: load.cursor ?? undefined } },
      }),
    );
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setLoad((prev) =>
      prev.status === 'ready'
        ? {
            status: 'ready',
            events: [...prev.events, ...outcome.data.items.filter((e) => !prev.events.some((p) => p.id === e.id))],
            cursor: outcome.data.page.next_cursor ?? null,
            more: Boolean(outcome.data.page.next_cursor),
          }
        : prev,
    );
  }

  const label = (key: string) => t(`settings.key.${i18nKeyOf(key)}.label`, { defaultValue: key });
  const rows =
    load.status === 'ready'
      ? historyRows(source ? load.events.flatMap((event) => source.read(event) ?? []) : load.events, keySet).filter((row) => !filter || row.key === filter)
      : [];
  const shown = (key: string, value: unknown) => (source && value == null ? source.unset : formatSettingValue(t, key, value, leaveTypes));

  function actor(event: AuditEvent): string {
    if (event.actor_kind !== 'USER') return t('settings.history_by_system');
    const person = event.actor_employee;
    if (!person) return t('settings.someone');
    return i18n.language.startsWith('en') ? person.full_name_en : person.full_name_ar;
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DrawerContent closeLabel={t('common.close')} className="gap-4 overflow-y-auto p-6">
        <DialogTitle className="text-lg font-semibold">{t('settings.history')}</DialogTitle>
        <DialogDescription className="sr-only">{t('settings.history')}</DialogDescription>
        {keys.length > 1 ? (
          <div className="flex flex-col gap-1">
            <label htmlFor={filterId} className="text-sm font-medium">
              {t('settings.history_filter')}
            </label>
            <Select id={filterId} value={filter} onChange={(event) => setFilter(event.target.value)} className="max-w-sm">
              <option value="">{t('settings.history_all')}</option>
              {keys.map((key) => (
                <option key={key} value={key}>
                  {label(key)}
                </option>
              ))}
            </Select>
          </div>
        ) : null}
        {load.status === 'loading' || load.status === 'idle' ? <LoadingState lines={4} /> : null}
        {load.status === 'failed' ? (
          load.failure.kind === 'denied' ? (
            <DeniedState headingLevel={3} description={t('settings.history_denied')} />
          ) : (
            <ApiFailureState failure={load.failure} />
          )
        ) : null}
        {load.status === 'ready' && rows.length === 0 && !load.more ? (
          <EmptyState headingLevel={3} title={t('settings.history_empty')} />
        ) : null}
        {rows.length > 0 ? (
          <ol className="flex flex-col divide-y divide-border">
            {rows.map((row) => (
              <li key={row.id} className="flex flex-col gap-1 py-3 text-sm">
                <span className="font-medium">{label(row.key)}</span>
                <span>
                  {t('settings.history_line', {
                    before: shown(row.key, row.before),
                    after: shown(row.key, row.after),
                    interpolation: { escapeValue: false },
                  })}
                </span>
                <span className="text-xs text-muted-foreground">
                  {dates.instant(row.at)} · {actor(row.event)}
                </span>
              </li>
            ))}
          </ol>
        ) : null}
        {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
        {load.status === 'ready' && load.more ? (
          <Button
            type="button"
            variant="outline"
            onClick={() => void loadMore()}
            disabled={loadingMore}
            className="self-start"
          >
            {t('settings.history_more')}
          </Button>
        ) : null}
      </DrawerContent>
    </Dialog>
  );
}
