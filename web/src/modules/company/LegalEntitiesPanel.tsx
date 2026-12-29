import { currentLocale } from '@/app/i18n';
import { Building2Icon, CircleCheckIcon, CircleMinusIcon, PlusIcon } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses, rowFocusClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { cn } from '@/lib/utils';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LegalEntityDrawer } from './LegalEntityDrawer';
import type { LegalEntity } from './legalEntityForm';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

const PAGE_SIZE = 50;

type ListState =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; items: LegalEntity[]; nextCursor: string | null };

type DrawerState = { mode: 'closed' } | { mode: 'create' } | { mode: 'edit'; entity: LegalEntity };

/** Legal entities tab: table, cursor "load more", add/edit drawer. Entities are never deleted (status). */
export function LegalEntitiesPanel() {
  const { t, i18n } = useAdminTranslation();
  const locale = currentLocale(i18n);
  const client = useApiClient();
  const { can } = usePermissions();
  const mayEdit = can(PERMISSION.companyUpdate);

  const [list, setList] = useState<ListState>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [drawer, setDrawer] = useState<DrawerState>({ mode: 'closed' });
  const [notice, setNotice] = useState<string | null>(null);
  const firstNewRow = useRef<number | null>(null);
  const tableRef = useRef<HTMLTableSectionElement>(null);
  // Bumped on every first-page load (retry, unmount); a "load more" answer from an older generation is
  // dropped so it cannot overwrite the reloaded list (QA #187 F1).
  const generation = useRef(0);

  useEffect(() => {
    let active = true;
    generation.current += 1;
    setList({ status: 'loading' });
    setLoadingMore(false);
    setMoreFailure(null);
    void callApi(() => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: PAGE_SIZE } } })).then(
      (outcome) => {
        if (!active) return;
        setList(
          outcome.ok
            ? { status: 'ready', items: outcome.data.items, nextCursor: outcome.data.page.next_cursor }
            : { status: 'failed', failure: outcome.failure },
        );
      },
    );
    return () => {
      active = false;
      generation.current += 1;
    };
  }, [client, attempt]);

  // "Load more" moves focus to the first new row (ux/02 §5 pattern), so keyboard users continue there.
  useEffect(() => {
    if (firstNewRow.current === null || !tableRef.current) return;
    const row = tableRef.current.querySelectorAll<HTMLElement>('tr')[firstNewRow.current];
    row?.focus();
    firstNewRow.current = null;
  });

  const loadMore = useCallback(async () => {
    if (list.status !== 'ready' || !list.nextCursor) return;
    const requestGeneration = generation.current;
    setLoadingMore(true);
    setMoreFailure(null);
    const cursor = list.nextCursor;
    const outcome = await callApi(() =>
      client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: PAGE_SIZE, cursor } } }),
    );
    if (requestGeneration !== generation.current) return; // stale: the list was reloaded meanwhile
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    // Functional update: keeps an edit/create saved while the page was loading; a locally added entity
    // that also arrives in this page is not shown twice (QA #187 F4).
    setList((prev) => {
      if (prev.status !== 'ready') return prev;
      firstNewRow.current = prev.items.length;
      return { status: 'ready', items: appendUnique(prev.items, outcome.data.items), nextCursor: outcome.data.page.next_cursor };
    });
  }, [client, list]);

  function onSaved(entity: LegalEntity, created: boolean) {
    setDrawer({ mode: 'closed' });
    setNotice(created ? t('entities.created') : t('entities.updated'));
    setList((prev) => {
      if (prev.status !== 'ready') return prev;
      const items = created
        ? [...prev.items, entity]
        : prev.items.map((item) => (item.id === entity.id ? entity : item));
      return { ...prev, items };
    });
  }

  if (list.status === 'loading') return <LoadingState lines={4} />;
  if (list.status === 'failed') return <ApiFailureState failure={list.failure} onRetry={() => setAttempt((n) => n + 1)} />;

  const addButton = mayEdit ? (
    <Button onClick={() => setDrawer({ mode: 'create' })}>
      <PlusIcon aria-hidden="true" />
      {t('entities.add')}
    </Button>
  ) : null;

  return (
    <section aria-labelledby="entities-heading" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="entities-heading" className="text-lg font-semibold">
          {t('company.tab.entities')}
        </h2>
        {list.items.length > 0 ? addButton : null}
      </div>

      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {!mayEdit ? <InlineMessage>{t('company.readonly')}</InlineMessage> : null}

      {list.items.length === 0 ? (
        <EmptyState icon={Building2Icon} title={t('entities.empty_title')} description={t('entities.empty')} action={addButton} />
      ) : (
        <div
          className={cn('relative overflow-x-auto rounded-card border border-border', focusRingClasses)}
          role="region"
          aria-labelledby="entities-heading"
          tabIndex={0}
        >
          <table className="w-full text-sm">
            <caption className="sr-only">{t('entities.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 text-start font-medium">
                  {t('entities.col.name')}
                </th>
                <th scope="col" className="px-4 py-3 text-start font-medium">
                  {t('entities.col.cr')}
                </th>
                <th scope="col" className="px-4 py-3 text-start font-medium">
                  {t('entities.col.unified')}
                </th>
                <th scope="col" className="px-4 py-3 text-start font-medium">
                  {t('entities.col.gosi')}
                </th>
                <th scope="col" className="px-4 py-3 text-start font-medium">
                  {t('entities.col.status')}
                </th>
                {mayEdit ? (
                  <th scope="col" className="px-4 py-3 text-end font-medium">
                    <span className="sr-only">{t('entities.col.actions')}</span>
                  </th>
                ) : null}
              </tr>
            </thead>
            <tbody ref={tableRef}>
              {list.items.map((entity) => {
                const name = locale === 'ar' ? entity.name_ar : entity.name_en;
                const other = locale === 'ar' ? entity.name_en : entity.name_ar;
                return (
                  <tr key={entity.id} tabIndex={-1} className={cn('border-t border-border', rowFocusClasses)}>
                    <th scope="row" className="px-4 py-3 text-start font-medium">
                      <span className="block">{name}</span>
                      <bdi className="block text-xs font-normal text-muted-foreground" lang={locale === 'ar' ? 'en' : 'ar'}>
                        {other}
                      </bdi>
                    </th>
                    <IdentifierCell value={entity.cr_number} />
                    <IdentifierCell value={entity.unified_number} />
                    <IdentifierCell value={entity.gosi_registration_no} />
                    <td className="px-4 py-3">
                      <StatusBadge status={entity.status} />
                    </td>
                    {mayEdit ? (
                      <td className="px-4 py-3 text-end">
                        <Button variant="ghost" size="sm" onClick={() => setDrawer({ mode: 'edit', entity })}>
                          {t('common.edit')}{' '}
                          <span className="sr-only">{name}</span>
                        </Button>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
      {list.nextCursor ? (
        <div>
          <Button variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
            {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
          </Button>
        </div>
      ) : null}

      {drawer.mode !== 'closed' ? (
        <LegalEntityDrawer
          entity={drawer.mode === 'edit' ? drawer.entity : null}
          onClose={() => setDrawer({ mode: 'closed' })}
          onSaved={onSaved}
        />
      ) : null}
    </section>
  );
}

function IdentifierCell({ value }: { value: string | null }) {
  const { t } = useAdminTranslation();
  return (
    <td className="px-4 py-3 text-start">
      {value ? (
        <bdi dir="ltr" className="font-mono tabular-nums">
          {value}
        </bdi>
      ) : (
        <span className="text-muted-foreground">
          <span aria-hidden="true">—</span>
          <span className="sr-only">{t('common.notSet')}</span>
        </span>
      )}
    </td>
  );
}

/** Status = icon SHAPE + text (never colour alone, WCAG 1.4.1). */
export function StatusBadge({ status }: { status: LegalEntity['status'] }) {
  const { t } = useAdminTranslation();
  const active = status === 'ACTIVE';
  const Icon = active ? CircleCheckIcon : CircleMinusIcon;
  return (
    <span
      className={
        active
          ? 'inline-flex items-center gap-1.5 rounded-badge border border-success-border bg-success-bg px-2 py-0.5 text-xs font-medium text-success-fg'
          : 'inline-flex items-center gap-1.5 rounded-badge border border-border bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground'
      }
    >
      <Icon className="size-3.5" aria-hidden="true" />
      {t(`entities.status.${status}`)}
    </span>
  );
}
