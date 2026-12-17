import { ArrowRightIcon, CircleAlertIcon, ClockIcon, PlusIcon, Trash2Icon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PEOPLE_PATHS } from '../paths';
import { Badge, Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { DiscardDialog } from './DiscardDialog';
import { ENDS_SOON_DAYS, daysLeft } from './draftModel';
import { type EmployeeDraftItem, draftsApi } from './draftsApi';

/** `/people/employee-drafts` — the people of the company whose entry is not finished. */
export function DraftListPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => draftsApi.list(client), [client]);
  const [discarding, setDiscarding] = useState<{ id: string; name: string | null } | null>(null);
  const [notice, setNotice] = useState(false);
  const start = (
    <Button asChild>
      <Link href={PEOPLE_PATHS.newDraft}>
        <PlusIcon aria-hidden="true" />
        {t('draft.list.start')}
      </Link>
    </Button>
  );
  return (
    <>
      <Link
        href={PEOPLE_PATHS.employees}
        className="mb-4 inline-flex items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      >
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('draft.list.back')}
      </Link>
      <PageHeader title={t('draft.list.title')} subtitle={t('draft.list.subtitle')} actions={start} />
      <InlineMessage className="mb-6 flex flex-col gap-1">
        <p>{t('draft.rules')}</p>
        <p>{t('draft.shared')}</p>
      </InlineMessage>
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {t('draft.list.discarded')}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={UserPlusIcon} title={t('draft.list.emptyTitle')} description={t('draft.list.empty')} />
      ) : (
        <ul className="flex flex-col gap-3">
          {state.data.items.map((item) => (
            <DraftCard key={item.id} item={item} onDiscard={(name) => setDiscarding({ id: item.id, name })} />
          ))}
        </ul>
      )}
      {discarding ? (
        <DiscardDialog
          {...discarding}
          onClose={() => setDiscarding(null)}
          onDone={() => {
            setDiscarding(null);
            setNotice(true);
            reload();
          }}
        />
      ) : null}
    </>
  );
}

function DraftCard({ item, onDiscard }: { item: EmployeeDraftItem; onDiscard: (name: string | null) => void }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const name = pick(item.name_ar ?? '', item.name_en ?? '') || item.name_ar || item.name_en;
  const shown = name ?? t('draft.list.noName');
  const by = item.created_by;
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 sm:flex-row sm:items-center sm:justify-between">
      <div className="flex min-w-0 flex-col gap-1">
        <h2 className="text-base font-semibold break-words">{shown}</h2>
        <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground">
          {item.employee_code ? (
            <span>
              {t('draft.list.code')}: <Ltr>{item.employee_code}</Ltr>
            </span>
          ) : null}
          <span>{by ? t('draft.list.startedBy', { name: pick(by.full_name_ar, by.full_name_en) }) : t('draft.list.startedUnknown')}</span>
          <span>{t('draft.list.saved', { date: dates.instant(item.updated_at) })}</span>
        </p>
        <span>
          <DaysLeft expiresAt={item.expires_at} />
        </span>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button asChild>
          <Link href={PEOPLE_PATHS.draft(item.id)} aria-label={t('draft.list.openNamed', { name: shown })}>
            {t('draft.list.open')}
          </Link>
        </Button>
        <Button variant="outline" aria-label={t('draft.list.discardNamed', { name: shown })} onClick={() => onDiscard(name ?? null)}>
          <Trash2Icon aria-hidden="true" />
          {t('draft.list.discard')}
        </Button>
      </div>
    </li>
  );
}

export function DaysLeft({ expiresAt }: { expiresAt: string }) {
  const { t } = usePeopleTranslation();
  const days = daysLeft(expiresAt);
  const tone = days === 0 ? 'danger' : days <= ENDS_SOON_DAYS ? 'warning' : 'muted';
  return (
    <Badge tone={tone} icon={days === 0 ? CircleAlertIcon : ClockIcon}>
      {days === 0 ? t('draft.left.today') : t('draft.left.left', { count: days })}
    </Badge>
  );
}
