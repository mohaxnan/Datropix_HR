import { FileUpIcon, FingerprintIcon, PlusIcon, UploadIcon } from 'lucide-react';
import { type ChangeEvent, type FormEvent, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, FormDialog, LoadMore, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { addDays } from '@datropix/date-utils';
import {
  type Errors,
  MAX_IMPORT_LINES,
  type PunchFilePreview,
  type PunchFormField,
  type PunchFormValues,
  previewPunchFile,
  saudiDateOf,
  serverFieldErrors,
  toSaudiInstant,
  validatePunchForm,
} from './timeModel';
import { OutsidePunchesView } from './OutsidePunches';
import { readPunchesQuery } from './paths';
import { timeApi } from './timeApi';
import type { PunchImportResult, PunchRecord } from './timeTypes';
import { Clock, EmployeeSelect, timeTdClasses, timeThClasses, useEmployeeDirectory } from './timeUi';
import { PositionButton, PunchPlaceFacts, PunchPositionDialog } from './punchPlaces/PunchFacts';
import { PUNCH_FILTERS, type PunchFilter, matchesPunchFilter, outsideByDay } from './punchPlaces/punchFactsModel';
import { useTimeTranslation } from './useTimeTranslation';

type View = 'list' | 'outside' | 'import';

/** `/time/punches` — an employee's punches (with "Add punch" by hand), the punches outside the windows and the biometric file import. */
export function PunchesPage() {
  const { t } = useTimeTranslation();
  const permissions = usePermissions();
  const link = readPunchesQuery(useLocationSearch());
  const canImport = permissions.can(PERMISSION.timePunchManage);
  const canReadOutside = canImport && permissions.can(PERMISSION.timeAttendanceRead);
  const [chosen, setView] = useState<View>(link.outside ? 'outside' : 'list');
  const view = chosen === 'outside' && !canReadOutside ? 'list' : chosen;
  return (
    <>
      <PageHeader title={t('punches.title')} subtitle={t('punches.subtitle')} />
      {canImport ? (
        <FilterTabs
          label={t('punches.title')}
          value={view}
          onChange={setView}
          tabs={[
            { key: 'list', label: t('punches.tab.list') },
            ...(canReadOutside ? [{ key: 'outside' as const, label: t('outsideWindow.tab') }] : []),
            { key: 'import', label: t('punches.tab.import') },
          ]}
        />
      ) : null}
      {view === 'outside' ? <OutsidePunchesView employee={link.employee} days={link.days} /> : view === 'list' || !canImport ? <PunchListView /> : <ImportView />}
    </>
  );
}

function PunchListView() {
  const { t } = useTimeTranslation();
  const today = useTodayCivilDate();
  const permissions = usePermissions();
  const directory = useEmployeeDirectory();
  const [draft, setDraft] = useState({ employee_id: '', from: addDays(today, -6), to: today });
  const [query, setQuery] = useState<typeof draft | null>(null);
  const [adding, setAdding] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [rangeError, setRangeError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);

  function apply(event: FormEvent) {
    event.preventDefault();
    if (!draft.employee_id) {
      setRangeError('time:punches.chooseFirst');
      return;
    }
    if (draft.to < draft.from) {
      setRangeError('time:error.BEFORE_FROM');
      return;
    }
    setRangeError(null);
    setQuery(draft);
  }

  return (
    <>
      <form onSubmit={apply} className="mb-4 grid grid-cols-1 items-end gap-4 sm:grid-cols-2 lg:grid-cols-4" role="search">
        <Field label={t('punches.filter.employee')} required>
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={directory.list}
              value={draft.employee_id}
              onChange={(id) => setDraft((prev) => ({ ...prev, employee_id: id }))}
              placeholder={t('common.chooseEmployee')}
            />
          )}
        </Field>
        <Field label={t('punches.filter.from')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              name="from"
              max={today}
              value={draft.from}
              onChange={(event) => setDraft((prev) => ({ ...prev, from: event.target.value }))}
            />
          )}
        </Field>
        <Field label={t('punches.filter.to')} hint={t('punches.filter.rangeHint')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              name="to"
              max={today}
              value={draft.to}
              onChange={(event) => setDraft((prev) => ({ ...prev, to: event.target.value }))}
            />
          )}
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="submit">{t('punches.filter.show')}</Button>
          {permissions.can(PERMISSION.timePunchManage) ? (
            <Button type="button" variant="outline" onClick={() => setAdding(true)}>
              <PlusIcon aria-hidden="true" />
              {t('punches.add')}
            </Button>
          ) : null}
        </div>
      </form>
      {rangeError ? (
        <InlineMessage tone="danger" role="alert" className="mb-4">
          {t(rangeError)}
        </InlineMessage>
      ) : null}
      <Notice text={notice} />
      {query ? (
        <PunchTable key={`${query.employee_id}|${query.from}|${query.to}|${version}`} {...query} />
      ) : (
        <EmptyState icon={FingerprintIcon} title={t('punches.pickTitle')} description={t('punches.pick')} />
      )}
      {adding ? (
        <PunchDialog
          directory={directory}
          employeeId={draft.employee_id}
          onClose={() => setAdding(false)}
          onSaved={(punch) => {
            setAdding(false);
            setNotice(t('punches.saved'));
            const day = saudiDateOf(punch.punched_at);
            setQuery((prev) =>
              prev && prev.employee_id === punch.employee_id && day >= prev.from && day <= prev.to
                ? prev
                : { employee_id: punch.employee_id, from: day, to: day },
            );
            setVersion((n) => n + 1);
          }}
        />
      ) : null}
    </>
  );
}

/**
 * An employee's punches with their place facts (T-0242 W3): verdict and place by name, distance, accuracy, flags;
 * filters "outside the fence" / "mocked position" over the loaded pages; outside-the-fence counts per day. A position
 * is never in this list: "show position" opens one punch, for `time.punch_position.read` only.
 */
function PunchTable({ employee_id, from, to }: { employee_id: string; from: string; to: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const list = usePaged((cursor) => timeApi.listPunches(client, { employee_id, from, to, cursor }), [client, employee_id, from, to]);
  const [filter, setFilter] = useState<PunchFilter>('all');
  const [opened, setOpened] = useState<PunchRecord | null>(null);

  if (list.state.status === 'loading') return <LoadingState lines={5} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) {
    return <EmptyState icon={FingerprintIcon} title={t('punches.emptyTitle')} description={t('punches.empty')} />;
  }
  const rows = list.items.filter((punch) => matchesPunchFilter(punch, filter));
  const outsideDays = outsideByDay(list.items);
  return (
    <>
      <FilterTabs
        label={t('punchView.filter')}
        value={filter}
        onChange={setFilter}
        tabs={PUNCH_FILTERS.map((key) => ({ key, label: t(`punchView.filters.${key}`) }))}
      />
      {outsideDays.length > 0 ? (
        <section aria-labelledby="outside-by-day" className="mb-4 text-sm">
          <h2 id="outside-by-day" className="mb-1 font-medium">
            {t('punchView.outsideByDay')}
          </h2>
          <ul className="flex flex-wrap gap-x-4 gap-y-1">
            {outsideDays.map((day) => (
              <li key={day.date}>
                {t('punchView.outsideOnDay', { date: dates.civil(day.date), n: day.count })}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {list.hasMore && filter !== 'all' ? (
        <p className="mb-2 text-xs text-muted-foreground">{t('punchView.loadedOnly')}</p>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState icon={FingerprintIcon} title={t('punchView.noneTitle')} description={t(`punchView.none.${filter}`)} />
      ) : (
        <TableRegion label={t('punches.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('punches.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('punches.col.date')}</th>
                <th scope="col" className={timeThClasses}>{t('punches.col.time')}</th>
                <th scope="col" className={timeThClasses}>{t('punches.col.direction')}</th>
                <th scope="col" className={timeThClasses}>{t('punches.col.source')}</th>
                <th scope="col" className={timeThClasses}>{t('punchView.col.place')}</th>
                <th scope="col" className={timeThClasses}>
                  <span className="sr-only">{t('punchView.col.actions')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((punch) => (
                <tr key={punch.id} className="border-t border-border">
                  <th scope="row" className={timeThClasses}>
                    {dates.civil(saudiDateOf(punch.punched_at))}
                  </th>
                  <td className={timeTdClasses}>
                    <Clock instant={punch.punched_at} />
                  </td>
                  <td className={timeTdClasses}>{t(`direction.${punch.direction}`)}</td>
                  <td className={timeTdClasses}>{t(`source.${punch.source}`)}</td>
                  <td className={timeTdClasses}>
                    <PunchPlaceFacts punch={punch} />
                  </td>
                  <td className={timeTdClasses}>
                    <PositionButton punch={punch} onOpen={setOpened} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {opened ? <PunchPositionDialog punch={opened} onClose={() => setOpened(null)} /> : null}
    </>
  );
}

const PUNCH_FIELDS = ['employee_id', 'date', 'time'] as const;

/** Add one punch by hand (HR): employee, Saudi date + time, in / out. */
function PunchDialog({
  directory,
  employeeId,
  onClose,
  onSaved,
}: {
  directory: ReturnType<typeof useEmployeeDirectory>;
  employeeId: string;
  onClose: () => void;
  onSaved: (punch: PunchRecord) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<PunchFormValues>({ employee_id: employeeId, date: today, time: '', direction: 'IN' });
  const [errors, setErrors] = useState<Errors<PunchFormField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function set<K extends keyof PunchFormValues>(field: K, value: PunchFormValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validatePunchForm(values, today);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      timeApi.createPunch(client, {
        employee_id: values.employee_id,
        punched_at: toSaudiInstant(values.date, values.time),
        direction: values.direction,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, PUNCH_FIELDS, { punched_at: 'time' });
    setErrors(server);
    setFailure(Object.keys(server).length > 0 ? null : outcome.failure);
    return Object.keys(server).length > 0;
  }

  const error = (field: PunchFormField) => (errors[field] ? t(errors[field]!) : undefined);

  return (
    <FormDialog
      title={t('punches.addTitle')}
      description={t('punches.addDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('punches.filter.employee')} required error={error('employee_id')}>
        {(control) => (
          <EmployeeSelect
            control={control}
            employees={directory.list}
            value={values.employee_id}
            onChange={(id) => set('employee_id', id)}
            placeholder={t('common.chooseEmployee')}
          />
        )}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('punches.field.date')} required error={error('date')}>
          {(control) => (
            <Input {...control} type="date" dir="ltr" name="date" max={today} value={values.date} onChange={(event) => set('date', event.target.value)} />
          )}
        </Field>
        <Field label={t('punches.field.time')} required hint={t('punches.field.timeHint')} error={error('time')}>
          {(control) => (
            <Input {...control} type="time" dir="ltr" name="time" value={values.time} onChange={(event) => set('time', event.target.value)} />
          )}
        </Field>
      </div>
      <Field label={t('punches.field.direction')} required>
        {(control) => (
          <Select
            {...control}
            name="direction"
            value={values.direction}
            onChange={(event) => set('direction', event.target.value as PunchFormValues['direction'])}
          >
            <option value="IN">{t('direction.IN')}</option>
            <option value="OUT">{t('direction.OUT')}</option>
          </Select>
        )}
      </Field>
    </FormDialog>
  );
}

// --- import --------------------------------------------------------------------------------------

type ImportState =
  | { step: 'choose' }
  | { step: 'preview'; fileName: string | null; text: string; preview: PunchFilePreview }
  | { step: 'importing'; fileName: string | null; text: string; preview: PunchFilePreview }
  | { step: 'done'; result: PunchImportResult };

/** Pick (or paste) the device export → preview the first lines → import → what was stored and which lines failed. */
function ImportView() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const [state, setState] = useState<ImportState>({ step: 'choose' });
  const [pasted, setPasted] = useState('');
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [readError, setReadError] = useState(false);

  async function chooseFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;
    setReadError(false);
    try {
      const text = await file.text();
      setFailure(null);
      setState({ step: 'preview', fileName: file.name, text, preview: previewPunchFile(text) });
    } catch {
      setReadError(true);
    }
  }

  function previewPasted() {
    setFailure(null);
    setState({ step: 'preview', fileName: null, text: pasted, preview: previewPunchFile(pasted) });
  }

  async function runImport() {
    if (state.step !== 'preview') return;
    setFailure(null);
    setState({ ...state, step: 'importing' });
    const outcome = await callApi(() => timeApi.importPunches(client, state.text));
    if (outcome.ok) setState({ step: 'done', result: outcome.data });
    else {
      setFailure(outcome.failure);
      setState({ ...state, step: 'preview' });
    }
  }

  if (state.step === 'done') {
    return (
      <ImportResultView
        result={state.result}
        onAgain={() => {
          setPasted('');
          setState({ step: 'choose' });
        }}
      />
    );
  }

  if (state.step === 'preview' || state.step === 'importing') {
    const { preview } = state;
    const columns = Math.max(0, ...preview.rows.map((row) => row.length), preview.header?.length ?? 0);
    return (
      <section aria-labelledby="punch-preview-heading" className="flex flex-col gap-4">
        <h2 id="punch-preview-heading" className="text-base font-semibold">
          {t('import.previewTitle')}
        </h2>
        <p className="text-sm text-muted-foreground">
          {state.fileName ? (
            <>
              <Ltr>{state.fileName}</Ltr> ·{' '}
            </>
          ) : null}
          {t('import.lines', { n: preview.lineCount - (preview.header ? 1 : 0) })} · {t(`import.separator.${preview.separator === '\t' ? 'tab' : preview.separator === ';' ? 'semicolon' : 'comma'}`)}
          {preview.header ? ` · ${t('import.headerFound')}` : ''}
        </p>
        {preview.problem ? (
          <InlineMessage tone="danger" role="alert">
            {t(`error.${preview.problem}`, { max: MAX_IMPORT_LINES })}
          </InlineMessage>
        ) : (
          <TableRegion label={t('import.previewCaption')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('import.previewCaption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={timeThClasses}>#</th>
                  {Array.from({ length: columns }, (_, index) => (
                    <th key={index} scope="col" className={timeThClasses}>
                      {preview.header?.[index] ? <Ltr>{preview.header[index]}</Ltr> : t('import.column', { n: index + 1 })}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {preview.rows.map((row, rowIndex) => (
                  <tr key={rowIndex} className="border-t border-border">
                    <th scope="row" className={`${timeThClasses} tabular-nums`}>
                      {rowIndex + 1 + (preview.header ? 1 : 0)}
                    </th>
                    {Array.from({ length: columns }, (_, index) => (
                      <td key={index} className={timeTdClasses}>
                        <Ltr>{row[index] ?? ''}</Ltr>
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
        )}
        <p className="text-xs text-muted-foreground">{t('import.previewNote')}</p>
        {failure ? <SaveFailureMessage failure={failure} /> : null}
        <div className="flex flex-wrap gap-2">
          <Button type="button" onClick={() => void runImport()} disabled={preview.problem !== null || state.step === 'importing'}>
            <UploadIcon aria-hidden="true" />
            {state.step === 'importing' ? t('import.importing') : t('import.run')}
          </Button>
          <Button type="button" variant="outline" disabled={state.step === 'importing'} onClick={() => setState({ step: 'choose' })}>
            {t('import.back')}
          </Button>
        </div>
      </section>
    );
  }

  return (
    <section aria-labelledby="punch-import-heading" className="flex max-w-3xl flex-col gap-4">
      <h2 id="punch-import-heading" className="text-base font-semibold">
        {t('import.title')}
      </h2>
      <p className="text-sm text-muted-foreground">{t('import.format')}</p>
      <pre dir="ltr" className="overflow-x-auto rounded-input border border-border bg-muted p-3 font-mono text-xs">
        {'E1001,2026-12-10 07:58,IN\nE1001,2026-12-10 17:04,OUT'}
      </pre>
      <div>
        <label
          htmlFor="punch-file"
          className="inline-flex h-(--control-height) cursor-pointer items-center gap-2 rounded-input border border-input bg-card px-4 text-sm font-medium focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2 focus-within:ring-offset-background hover:bg-muted"
        >
          <FileUpIcon className="size-4" aria-hidden="true" />
          {t('import.chooseFile')}
        </label>
        <input id="punch-file" type="file" accept=".csv,.txt,.tsv,text/csv,text/plain" className="sr-only" onChange={(event) => void chooseFile(event)} />
        {readError ? (
          <InlineMessage tone="danger" role="alert" className="mt-2">
            {t('import.readFailed')}
          </InlineMessage>
        ) : null}
      </div>
      <Field label={t('import.pasteLabel')} hint={t('import.pasteHint')}>
        {(control) => (
          <textarea
            {...control}
            name="csv"
            rows={6}
            dir="ltr"
            className="w-full rounded-input border border-input bg-card px-3 py-2 font-mono text-xs text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
            value={pasted}
            onChange={(event) => setPasted(event.target.value)}
          />
        )}
      </Field>
      <div>
        <Button type="button" variant="outline" disabled={!pasted.trim()} onClick={previewPasted}>
          {t('import.previewPasted')}
        </Button>
      </div>
    </section>
  );
}

function ImportResultView({ result, onAgain }: { result: PunchImportResult; onAgain: () => void }) {
  const { t } = useTimeTranslation();
  const tiles: Array<[string, number]> = [
    [t('import.result.imported'), result.imported],
    [t('import.result.duplicates'), result.duplicates],
    [t('import.result.errors'), result.errors.length],
  ];
  return (
    <section aria-labelledby="punch-result-heading" className="flex flex-col gap-4">
      <h2 id="punch-result-heading" className="text-base font-semibold">
        {t('import.result.title')}
      </h2>
      <div role="status">
        <InlineMessage tone={result.errors.length > 0 ? 'warning' : 'success'}>
          {t('import.result.summary', { valid: result.valid_lines, imported: result.imported })}
        </InlineMessage>
      </div>
      <dl className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        {tiles.map(([label, value]) => (
          <div key={label} className="rounded-card border border-border bg-card p-4">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-2xl font-semibold tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
      {result.errors.length > 0 ? (
        <TableRegion label={t('import.result.errorsCaption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('import.result.errorsCaption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('import.result.line')}</th>
                <th scope="col" className={timeThClasses}>{t('import.result.problem')}</th>
              </tr>
            </thead>
            <tbody>
              {result.errors.map((lineError) => (
                <tr key={`${lineError.line}-${lineError.code}`} className="border-t border-border">
                  <th scope="row" className={`${timeThClasses} tabular-nums`}>
                    {lineError.line}
                  </th>
                  <td className={timeTdClasses}>{t(`lineError.${lineError.code}`, { defaultValue: lineError.code })}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      ) : null}
      <div>
        <Button type="button" variant="outline" onClick={onAgain}>
          {t('import.again')}
        </Button>
      </div>
    </section>
  );
}
