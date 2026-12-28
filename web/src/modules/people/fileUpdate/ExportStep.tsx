import { DownloadIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { saveBlob } from '@/modules/letters/lettersModel';
import { type EmployeeFilters, NO_FILTERS, activeFilters, filtersFromUrl, setFilters } from '../listModel';
import { peopleApi } from '../peopleApi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { COLUMN_GROUPS, type FileUpdateColumn, groupOf, offeredColumns, refusedExportColumns } from './fileUpdateModel';

/** Step 1: whose files, only those with gaps or all, and which columns → the file to fill in. */
export function ExportStep() {
  const client = useApiClient();
  // The list this page was opened from, as it was then.
  const [filters] = useState(() => filtersFromUrl(window.location.search));
  const counts = useApiLoad(() => peopleApi.countEmployees(client, activeFilters(filters)), [client, filters]);
  if (counts.state.status === 'loading') return <LoadingState lines={4} />;
  if (counts.state.status === 'failed') return <ApiFailureState failure={counts.state.failure} onRetry={counts.reload} />;
  return <ExportForm filters={filters} found={counts.state.data.all} companyWide={!counts.state.data.limited} />;
}

function ExportForm({ filters, found, companyWide }: { filters: EmployeeFilters; found: number; companyWide: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const today = useTodayCivilDate();
  const filtered = Object.keys(setFilters(filters)).length > 0;
  const [fromList, setFromList] = useState(filtered);
  const [lackingOnly, setLackingOnly] = useState(true);
  const offered = offeredColumns({
    personalRead: can(PERMISSION.personalRead),
    personalWrite: can(PERMISSION.personalWrite),
    employeeWrite: can(PERMISSION.employeeWrite),
    companyWide,
  });
  // Only the work contact to start with: private data leaves the system only when it is asked for.
  const [columns, setColumns] = useState<ReadonlySet<FileUpdateColumn>>(() => new Set(offered.filter((code) => groupOf(code) === 'work')));
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<'done' | 'none' | ApiFailure | null>(null);
  const errorId = useId();

  function choose(codes: readonly FileUpdateColumn[], on: boolean) {
    setAnswer(null);
    setColumns((now) => new Set(offered.filter((code) => (codes.includes(code) ? on : now.has(code)))));
  }

  async function download() {
    if (busy) return;
    // No column named would mean every column to the server.
    if (columns.size === 0) return setAnswer('none');
    setBusy(true);
    setAnswer(null);
    const query = { ...activeFilters(fromList ? filters : NO_FILTERS), columns: [...columns].join(','), lacking_only: lackingOnly };
    const outcome = await callApi<unknown>(() => peopleApi.exportFileUpdate(client, query));
    setBusy(false);
    if (outcome.ok) saveBlob(`employee-file-update-${today}.xlsx`, outcome.data as Blob);
    setAnswer(outcome.ok ? 'done' : outcome.failure);
  }

  return (
    <form
      className="flex flex-col gap-5 text-sm"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        void download();
      }}
    >
      {filtered ? (
        <Choice legend={t('fileUpdate.who')}>
          <Radio name="who" checked={fromList} onChoose={() => setFromList(true)} label={t('fileUpdate.whoList', { count: found })} />
          <Radio name="who" checked={!fromList} onChoose={() => setFromList(false)} label={t('fileUpdate.whoAll')} />
        </Choice>
      ) : null}
      <Choice legend={t('fileUpdate.gaps')} hint={t('fileUpdate.gapsHint')}>
        <Radio name="gaps" checked={lackingOnly} onChoose={() => setLackingOnly(true)} label={t('fileUpdate.gapsOnly')} />
        <Radio name="gaps" checked={!lackingOnly} onChoose={() => setLackingOnly(false)} label={t('fileUpdate.gapsAll')} />
      </Choice>
      <Choice legend={t('fileUpdate.columns')} hint={t('fileUpdate.columnsHint')}>
        <div className="grid gap-4 sm:grid-cols-2">
          {COLUMN_GROUPS.map((group) => {
            const own = offered.filter((code) => groupOf(code) === group);
            if (own.length === 0) return null;
            const all = own.every((code) => columns.has(code));
            const name = t(`fileUpdate.group.${group}`);
            return (
              <fieldset key={group} className="min-w-0 rounded-input border border-border p-3">
                <legend className="px-1 font-medium">{name}</legend>
                {group === 'pay' ? <p className="mb-1 text-xs text-muted-foreground">{t('fileUpdate.payHint')}</p> : null}
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="max-sm:h-11"
                  aria-label={t(all ? 'fileUpdate.noneOf' : 'fileUpdate.allOf', { group: name })}
                  onClick={() => choose(own, !all)}
                >
                  {t(all ? 'fileUpdate.none' : 'fileUpdate.all')}
                </Button>
                {own.map((code) => (
                  <label key={code} className="flex min-h-9 items-center gap-2 max-sm:min-h-11">
                    <input
                      type="checkbox"
                      name={code}
                      className="size-4 shrink-0 accent-primary"
                      checked={columns.has(code)}
                      onChange={(event) => choose([code], event.target.checked)}
                    />
                    {t(`fileUpdate.column.${code}`)}
                  </label>
                ))}
              </fieldset>
            );
          })}
        </div>
      </Choice>
      <div>
        <Button type="submit" className="max-sm:h-11" aria-disabled={busy} aria-describedby={answer === 'none' ? errorId : undefined}>
          <DownloadIcon aria-hidden="true" />
          {t('fileUpdate.download')}
        </Button>
      </div>
      <p role="status" className="empty:hidden">
        {busy ? t('fileUpdate.downloading') : answer === 'done' ? t('fileUpdate.downloaded') : null}
      </p>
      {answer === 'none' ? (
        <p id={errorId} role="alert" className="font-medium text-danger-fg">
          {t('fileUpdate.columnsNone')}
        </p>
      ) : null}
      {answer && typeof answer === 'object' ? <ExportProblem failure={answer} /> : null}
    </form>
  );
}

function ExportProblem({ failure }: { failure: ApiFailure }) {
  const { t } = usePeopleTranslation();
  const refused = refusedExportColumns(failure.details);
  if (refused.length > 0) {
    return (
      <InlineMessage tone="danger" role="alert">
        {t('fileUpdate.downloadRefused', { columns: refused.map((code) => t(`fileUpdate.column.${code}`)).join(t('fileUpdate.comma')) })}
      </InlineMessage>
    );
  }
  if (failure.details.some((detail) => detail.code === 'TOO_MANY_ROWS')) {
    return (
      <InlineMessage tone="warning" role="alert">
        {t('fileUpdate.downloadTooMany')}
      </InlineMessage>
    );
  }
  return <SaveFailureMessage failure={failure} />;
}

function Choice({ legend, hint, children }: { legend: string; hint?: string; children: ReactNode }) {
  const id = useId();
  return (
    <fieldset className="min-w-0" aria-describedby={hint ? id : undefined}>
      <legend className="mb-1 font-semibold">{legend}</legend>
      {hint ? (
        <p id={id} className="mb-1 text-xs text-muted-foreground">
          {hint}
        </p>
      ) : null}
      {children}
    </fieldset>
  );
}

function Radio({ name, label, checked, onChoose }: { name: string; label: string; checked: boolean; onChoose: () => void }) {
  return (
    <label className="flex min-h-9 items-center gap-2 max-sm:min-h-11">
      <input type="radio" name={name} className="size-4 shrink-0 accent-primary" checked={checked} onChange={onChoose} />
      {label}
    </label>
  );
}
