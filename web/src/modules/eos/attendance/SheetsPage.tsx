import { CalendarCheckIcon, CalendarClockIcon, CalendarXIcon, FilterIcon, type LucideIcon, SearchIcon, XIcon } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FilterTabs, LoadMore, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { payGroupsApi } from '@/modules/payroll/payGroups/payGroupsApi';
import { usePeopleLookups } from '@/modules/people/usePeopleLookups';
import { eosApi } from '../eosApi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { NO_SHEET_FILTERS, SHEETS_STATES, SHEET_KINDS, type SheetFilters, type SheetItem, sheetPanelCount, sheetsQuery, withoutSheetPanel } from './sheetsModel';

const TABS = ['ALL', ...SHEETS_STATES] as const;
/** The longest text the server searches for. */
const SEARCH_MAX = 100;
const LOOK: Record<(typeof SHEETS_STATES)[number], { tone: 'muted' | 'info' | 'success'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: CalendarClockIcon },
  CONFIRMED: { tone: 'success', icon: CalendarCheckIcon },
  DISMISSED: { tone: 'muted', icon: CalendarXIcon },
};

/**
 * `/eos/settlement-sheets`: the attendance sheets of settlements (T-0326), the one asked for last first. For who reads settlements, and
 * for who confirms attendance: he sees those he may decide or reach. No amount is here.
 */
export function SheetsPage() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const [filters, setFilters] = useState<SheetFilters>(NO_SHEET_FILTERS);
  const [typed, setTyped] = useState('');
  const [panel, setPanel] = useState(false);
  const query = sheetsQuery(filters);
  const asked = JSON.stringify(query);
  const list = usePaged((cursor) => eosApi.sheets(client, { ...query, cursor }), [client, asked]);
  const narrowed = sheetPanelCount(filters);
  const filtered = narrowed > 0 || filters.state !== '' || filters.q.trim() !== '';
  const change = (next: Partial<SheetFilters>) => setFilters((now) => ({ ...now, ...next }));

  // Typing a name sends one request.
  useEffect(() => {
    if (typed === filters.q) return;
    const timer = window.setTimeout(() => setFilters((now) => ({ ...now, q: typed })), 300);
    return () => window.clearTimeout(timer);
  }, [typed, filters.q]);

  const total = list.state.status === 'ready' ? list.state.data.total : 0;
  return (
    <>
      <PageHeader
        title={t('attendance.sheets.title')}
        subtitle={t('attendance.sheets.subtitle')}
        actions={
          can(PERMISSION.eosRead) ? (
            <Button asChild variant="outline" className="max-md:h-11">
              <Link href={EOS_PATHS.list}>{t('attendance.sheets.toSettlements')}</Link>
            </Button>
          ) : undefined
        }
      />
      <FilterTabs
        label={t('list.filter')}
        tabs={TABS.map((key) => ({ key, label: key === 'ALL' ? t('list.all') : t(`attendance.sheets.state.${key}`) }))}
        value={filters.state || 'ALL'}
        onChange={(key) => change({ state: key === 'ALL' ? '' : key })}
      />
      <div className="mb-4 flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1 basis-60 sm:max-w-sm">
          <Field label={t('exit.list.search')}>{(control) => <Input {...control} type="search" name="q" maxLength={SEARCH_MAX} value={typed} onChange={(event) => setTyped(event.target.value)} />}</Field>
        </div>
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setPanel(true)}>
          <FilterIcon aria-hidden="true" />
          {narrowed > 0 ? t('exit.filter.active', { number: narrowed }) : t('exit.filter.title')}
        </Button>
        {narrowed > 0 ? (
          <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => change(withoutSheetPanel(filters))}>
            <XIcon aria-hidden="true" />
            {t('exit.filter.clear')}
          </Button>
        ) : null}
      </div>
      <p role="status" className="mb-2 text-sm text-muted-foreground empty:hidden">
        {total > 0 ? t('attendance.sheets.total', { count: total }) : null}
      </p>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length > 0 ? (
        <>
          <ul aria-label={t('attendance.sheets.title')} className="flex flex-col gap-3">
            {list.items.map((sheet) => (
              <SheetCard key={sheet.settlement_id} sheet={sheet} />
            ))}
          </ul>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      ) : filtered ? (
        <EmptyState
          icon={SearchIcon}
          title={t('attendance.sheets.emptyFiltered')}
          description={filters.kind === 'LEAVE' ? t('attendance.sheets.noLeave') : undefined}
          action={
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setTyped('');
                setFilters(NO_SHEET_FILTERS);
              }}
            >
              {t('exit.filter.clear')}
            </Button>
          }
        />
      ) : (
        <EmptyState icon={CalendarCheckIcon} title={t('attendance.sheets.emptyTitle')} description={t('attendance.sheets.empty')} />
      )}
      {panel ? (
        <SheetsPanel
          filters={filters}
          onClose={() => setPanel(false)}
          onApply={(next) => {
            change(next);
            setPanel(false);
          }}
        />
      ) : null}
    </>
  );
}

function SheetCard({ sheet }: { sheet: SheetItem }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const nameOf = (one: SheetItem['employee']) => (one ? pick(one.full_name_ar, one.full_name_en) : '');
  const name = nameOf(sheet.employee) || t('common.unknownEmployee');
  const look = sheet.state === 'NOT_ASKED' ? null : LOOK[sheet.state];
  const pending = sheet.state === 'PENDING';
  const facts: Array<[string, string | null]> = [
    ['payGroup', sheet.pay_group ? pick(sheet.pay_group.name_ar, sheet.pay_group.name_en ?? '') : null],
    ['from', dates.civil(sheet.from)],
    ['to', dates.civil(sheet.to)],
    ['asked', `${sheet.by_system ? `${t('attendance.bySystem')} · ` : ''}${dates.instant(sheet.asked_at)}`],
    ['waitsFor', pending ? sheet.waits_for.map(nameOf).join(t('attendance.and')) || null : null],
    [sheet.state === 'DISMISSED' ? 'leftOutBy' : 'confirmedBy', sheet.decided_at && !pending ? `${nameOf(sheet.decided_by) || t('attendance.noRecord')} · ${dates.instant(sheet.decided_at)}` : null],
  ];
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="text-base font-semibold wrap-anywhere">
          {name} {sheet.employee ? <bdi dir="ltr" className="font-mono text-xs font-normal text-muted-foreground">{sheet.employee.employee_code}</bdi> : null}
        </h2>
        <span className="rounded-badge bg-muted px-2 py-0.5 text-xs">{t(`attendance.sheets.kind.${sheet.kind}`)}</span>
        {look ? (
          <Badge tone={look.tone} icon={look.icon}>
            {t(`attendance.sheets.state.${sheet.state}`)}
          </Badge>
        ) : null}
        {pending && sheet.may_decide ? <span className="text-xs font-medium">{t('attendance.sheets.yours')}</span> : null}
        <Button asChild size="sm" variant="outline" className="ms-auto max-md:h-11">
          <Link href={EOS_PATHS.attendance(sheet.settlement_id)} aria-label={t('attendance.sheets.viewOf', { name })}>
            {t('list.view')}
          </Link>
        </Button>
      </div>
      <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
        {facts.map(([key, value]) =>
          value ? (
            <div key={key} className="min-w-0">
              <dt className="text-xs text-muted-foreground">{t(`attendance.sheets.fact.${key}`)}</dt>
              <dd className="wrap-anywhere">{value}</dd>
            </div>
          ) : null,
        )}
      </dl>
    </li>
  );
}

/** The filters behind the button; they apply together. A list the reader may not see, or that is empty, is not offered. */
function SheetsPanel({ filters, onApply, onClose }: { filters: SheetFilters; onApply: (next: SheetFilters) => void; onClose: () => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const pick = usePick();
  const lookups = usePeopleLookups();
  const groups = useApiLoad(() => payGroupsApi.list(client), [client]);
  const [draft, setDraft] = useState(filters);
  const wrong = !!draft.from && !!draft.to && draft.to < draft.from;
  const set = (next: Partial<SheetFilters>) => setDraft((now) => ({ ...now, ...next }));
  function apply(event: FormEvent) {
    event.preventDefault();
    if (!wrong) onApply(draft);
  }
  const choice = (key: 'kind' | 'payGroup' | 'entity', label: string, options: ReadonlyArray<readonly [string, string]>, hint?: string) =>
    options.length === 0 && !draft[key] ? null : (
      <Field label={label} hint={hint}>
        {(control) => (
          <Select {...control} name={key} value={draft[key]} onChange={(event) => set({ [key]: event.target.value })}>
            <option value="">{t('exit.filter.all')}</option>
            {options.map(([value, text]) => (
              <option key={value} value={value}>
                {text}
              </option>
            ))}
          </Select>
        )}
      </Field>
    );
  const entities = lookups.entities.map((one) => [one.id, pick(one.name_ar, one.name_en)] as const);
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('adjust.close')} className="overflow-y-auto p-6">
        <form noValidate onSubmit={apply} className="flex flex-col gap-4">
          <div>
            <DialogTitle>{t('exit.filter.title')}</DialogTitle>
            <DialogDescription>{t('exit.filter.text')}</DialogDescription>
          </div>
          {choice('kind', t('attendance.sheets.fact.kind'), SHEET_KINDS.map((key) => [key, t(`attendance.sheets.kind.${key}`)]), draft.kind === 'LEAVE' ? t('attendance.sheets.noLeave') : undefined)}
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label={t('exit.filter.from')}>{(control) => <Input {...control} type="date" name="from" value={draft.from} onChange={(event) => set({ from: event.target.value })} />}</Field>
            <Field label={t('exit.filter.to')} error={wrong ? t('exit.filter.toBeforeFrom') : undefined}>
              {(control) => <Input {...control} type="date" name="to" value={draft.to} onChange={(event) => set({ to: event.target.value })} />}
            </Field>
          </div>
          {choice('payGroup', t('exit.filter.payGroup'), groups.state.status === 'ready' ? groups.state.data.items.map((one) => [one.id, pick(one.name_ar, one.name_en ?? '')]) : [], t('exit.filter.payGroupHint'))}
          {entities.length > 1 || draft.entity ? choice('entity', t('list.by.entity'), entities) : null}
          <DialogFooter>
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => onApply(withoutSheetPanel(filters))}>
              {t('exit.filter.clear')}
            </Button>
            <Button type="submit" className="max-md:h-11">
              {t('exit.filter.apply')}
            </Button>
          </DialogFooter>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
