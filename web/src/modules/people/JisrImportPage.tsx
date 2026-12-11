import { CircleAlertIcon, CircleCheckIcon, CircleXIcon, ClockIcon, FileSpreadsheetIcon, UploadIcon } from 'lucide-react';
import { type ChangeEvent, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { serverFieldErrors } from './employeeForm';
import {
  type ColumnMapping,
  IMPORT_FIELDS,
  type ImportField,
  type ImportRow,
  MAX_IMPORT_BYTES,
  MAX_IMPORT_ROWS,
  autoMap,
  buildImportRows,
  cellText,
  findHeaderRow,
} from './jisrImport';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { Badge, Ltr, tdClasses, thClasses, useBilingual } from './peopleUi';
import { WorkbookError, readWorkbook } from './readWorkbook';
import { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

interface Sheet {
  fileName: string;
  rows: unknown[][];
  headerIndex: number;
}

type RowResult = { status: 'created'; id: string } | { status: 'failed'; message: string };

/**
 * `/people/import` — "Import from Jisr Excel": the HR user picks the employee export (.xlsx), checks
 * how columns were matched and which rows are ready, then creates the employees one by one through
 * the normal API (same checks, permissions and audit as the form). The file is read in the browser
 * only; nothing is uploaded except the employee records themselves.
 */
export function JisrImportPage() {
  const { t } = usePeopleTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.employeeWrite)) {
    return (
      <>
        <PageHeader title={t('import.title')} />
        <DeniedState />
      </>
    );
  }
  return <ImportFlow />;
}

function ImportFlow() {
  const { t } = usePeopleTranslation();
  const { t: tc } = useTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();

  const [legalEntityId, setLegalEntityId] = useState('');
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [mapping, setMapping] = useState<ColumnMapping | null>(null);
  const [reading, setReading] = useState(false);
  const [fileError, setFileError] = useState<string | null>(null);
  const [results, setResults] = useState<Map<number, RowResult>>(new Map());
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const stopRef = useRef(false);

  const entityId = legalEntityId || (lookups.entities.length === 1 ? lookups.entities[0]!.id : '');
  const headers = sheet ? (sheet.rows[sheet.headerIndex] ?? []).map((cell) => cellText(cell)) : [];
  const rows: ImportRow[] = useMemo(
    () =>
      sheet && mapping
        ? buildImportRows(sheet.rows, sheet.headerIndex, mapping, {
            legalEntityId: entityId,
            units: lookups.units,
            positions: lookups.positions,
            today,
          })
        : [],
    [sheet, mapping, entityId, lookups.units, lookups.positions, today],
  );
  const dataRowCount = sheet
    ? sheet.rows.slice(sheet.headerIndex + 1).filter((row) => row.some((cell) => cellText(cell) !== '')).length
    : 0;
  const ready = rows.filter((row) => row.input && results.get(row.line)?.status !== 'created');
  const withErrors = rows.filter((row) => !row.input).length;
  const created = [...results.values()].filter((r) => r.status === 'created').length;
  const failed = [...results.values()].filter((r) => r.status === 'failed').length;

  async function onFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;
    setFileError(null);
    setSheet(null);
    setMapping(null);
    setResults(new Map());
    if (!/\.xlsx$/i.test(file.name)) {
      setFileError(t('import.error.type'));
      return;
    }
    if (file.size > MAX_IMPORT_BYTES) {
      setFileError(t('import.error.size'));
      return;
    }
    setReading(true);
    try {
      const data = await readWorkbook(await file.arrayBuffer());
      const headerIndex = findHeaderRow(data.rows);
      setSheet({ fileName: file.name, rows: data.rows, headerIndex });
      setMapping(autoMap(data.rows[headerIndex] ?? []));
    } catch (error) {
      setFileError(t(error instanceof WorkbookError && error.reason === 'empty' ? 'import.error.empty' : 'import.error.unreadable'));
    } finally {
      setReading(false);
    }
  }

  function failureMessage(failure: ApiFailure): string {
    const fields = serverFieldErrors(failure.details);
    const first = Object.entries(fields)[0];
    if (first) return `${t(`form.field.${first[0]}`)}: ${t(first[1]!)}`;
    if (failure.kind === 'denied') return tc('admin:common.notAllowed');
    return tc(`error.codes.${failure.code}`, { defaultValue: tc('admin:common.saveFailed') });
  }

  async function runImport() {
    stopRef.current = false;
    setRunning(true);
    const queue = ready;
    setProgress({ done: 0, total: queue.length });
    for (let i = 0; i < queue.length; i += 1) {
      if (stopRef.current) break;
      const row = queue[i]!;
      const outcome = await callApi(() => peopleApi.createEmployee(client, row.input!));
      const result: RowResult = outcome.ok
        ? { status: 'created', id: outcome.data.id }
        : { status: 'failed', message: failureMessage(outcome.failure) };
      setResults((prev) => new Map(prev).set(row.line, result));
      setProgress({ done: i + 1, total: queue.length });
    }
    setRunning(false);
  }

  return (
    <>
      <PageHeader title={t('import.title')} subtitle={t('import.subtitle')} />
      <div className="flex max-w-5xl flex-col gap-6">
        <InlineMessage tone="info">{t('import.privacy')}</InlineMessage>

        <section aria-labelledby="import-step-1" className="flex flex-col gap-4 rounded-card border border-border p-4">
          <h2 id="import-step-1" className="text-base font-semibold">
            {t('import.step1')}
          </h2>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label={t('form.field.legal_entity_id')} required hint={t('import.hint.entity')}>
              {(control) => (
                <Select {...control} value={entityId} onChange={(e) => setLegalEntityId(e.target.value)} disabled={running}>
                  <option value="">{t('form.choose')}</option>
                  {lookups.entities.map((entity) => (
                    <option key={entity.id} value={entity.id}>
                      {pick(entity.name_ar, entity.name_en)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            <Field label={t('import.file')} hint={t('import.hint.file', { rows: MAX_IMPORT_ROWS })} error={fileError ?? undefined}>
              {(control) => (
                <input
                  {...control}
                  type="file"
                  accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                  onChange={(event) => void onFile(event)}
                  disabled={running || reading}
                  className={cn(
                    'block w-full rounded-input border border-input bg-card text-sm file:me-3 file:h-(--control-height) file:border-0 file:bg-secondary file:px-4 file:text-secondary-foreground',
                    focusRingClasses,
                  )}
                />
              )}
            </Field>
          </div>
        </section>

        {reading ? <LoadingState lines={4} label={t('import.reading')} /> : null}

        {!sheet && !reading ? (
          <EmptyState icon={FileSpreadsheetIcon} title={t('import.emptyTitle')} description={t('import.empty')} headingLevel={2} />
        ) : null}

        {sheet && mapping ? (
          <>
            <section aria-labelledby="import-step-2" className="flex flex-col gap-4 rounded-card border border-border p-4">
              <h2 id="import-step-2" className="text-base font-semibold">
                {t('import.step2')}
              </h2>
              <p className="text-sm text-muted-foreground">
                {t('import.fileSummary', { file: sheet.fileName, rows: dataRowCount, header: sheet.headerIndex + 1 })}
              </p>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {IMPORT_FIELDS.map((field) => (
                  <Field key={field} label={t(`import.field.${field}`)}>
                    {(control) => (
                      <Select
                        {...control}
                        value={mapping[field] === null ? '' : String(mapping[field])}
                        disabled={running}
                        onChange={(event) =>
                          setMapping((prev) => ({
                            ...prev!,
                            [field as ImportField]: event.target.value === '' ? null : Number(event.target.value),
                          }))
                        }
                      >
                        <option value="">{t('import.notInFile')}</option>
                        {headers.map((header, index) => (
                          <option key={index} value={index}>
                            {header || t('import.columnN', { n: index + 1 })}
                          </option>
                        ))}
                      </Select>
                    )}
                  </Field>
                ))}
              </div>
            </section>

            <section aria-labelledby="import-step-3" className="flex flex-col gap-4 rounded-card border border-border p-4">
              <h2 id="import-step-3" className="text-base font-semibold">
                {t('import.step3')}
              </h2>
              <div role="status" aria-live="polite" className="flex flex-wrap gap-2">
                <Badge tone="success" icon={CircleCheckIcon}>
                  {t('import.countReady', { n: ready.length })}
                </Badge>
                <Badge tone={withErrors ? 'danger' : 'muted'} icon={CircleAlertIcon}>
                  {t('import.countErrors', { n: withErrors })}
                </Badge>
                {created ? (
                  <Badge tone="info" icon={CircleCheckIcon}>
                    {t('import.countCreated', { n: created })}
                  </Badge>
                ) : null}
                {failed ? (
                  <Badge tone="danger" icon={CircleXIcon}>
                    {t('import.countFailed', { n: failed })}
                  </Badge>
                ) : null}
                {running ? (
                  <Badge tone="info" icon={ClockIcon}>
                    {t('import.progress', { done: progress.done, total: progress.total })}
                  </Badge>
                ) : null}
              </div>
              {dataRowCount > rows.length ? (
                <InlineMessage tone="warning">{t('import.truncated', { rows: MAX_IMPORT_ROWS })}</InlineMessage>
              ) : null}
              {!entityId ? <InlineMessage tone="warning">{t('import.needEntity')}</InlineMessage> : null}
              {rows.length === 0 ? (
                <EmptyState icon={FileSpreadsheetIcon} title={t('import.noRowsTitle')} description={t('import.noRows')} headingLevel={3} />
              ) : (
                <PreviewTable rows={rows} results={results} />
              )}
              <div className="flex flex-wrap gap-3">
                {running ? (
                  <Button variant="outline" onClick={() => (stopRef.current = true)}>
                    {t('import.stop')}
                  </Button>
                ) : (
                  <Button onClick={() => void runImport()} disabled={ready.length === 0 || !entityId}>
                    <UploadIcon aria-hidden="true" />
                    {t('import.create', { n: ready.length })}
                  </Button>
                )}
                {created && !running ? (
                  <Button asChild variant="outline">
                    <Link href={PEOPLE_PATHS.employees}>{t('import.toList')}</Link>
                  </Button>
                ) : null}
              </div>
            </section>
          </>
        ) : null}
      </div>
    </>
  );
}

function PreviewTable({ rows, results }: { rows: readonly ImportRow[]; results: ReadonlyMap<number, RowResult> }) {
  const { t } = usePeopleTranslation();
  return (
    <div
      className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
      role="region"
      aria-label={t('import.caption')}
      tabIndex={0}
    >
      <table className="w-full text-sm">
        <caption className="sr-only">{t('import.caption')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('import.col.line')}</th>
            <th scope="col" className={thClasses}>{t('import.col.code')}</th>
            <th scope="col" className={thClasses}>{t('import.col.name')}</th>
            <th scope="col" className={thClasses}>{t('import.col.id')}</th>
            <th scope="col" className={thClasses}>{t('import.col.hireDate')}</th>
            <th scope="col" className={thClasses}>{t('import.col.state')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const result = results.get(row.line);
            const problems = Object.entries(row.errors).filter(([, key]) => key);
            const name = [row.values.first_name_ar, row.values.family_name_ar].filter(Boolean).join(' ');
            return (
              <tr key={row.line} className="border-t border-border align-top">
                <td className={cn(tdClasses, 'tabular-nums')}>{row.line}</td>
                <th scope="row" className={thClasses}>
                  {row.values.employee_code ? <Ltr>{row.values.employee_code}</Ltr> : '—'}
                </th>
                <td className={tdClasses}>
                  <span className="block">{name || '—'}</span>
                  <bdi lang="en" className="block text-xs text-muted-foreground">
                    {[row.values.first_name_en, row.values.family_name_en].filter(Boolean).join(' ')}
                  </bdi>
                </td>
                <td className={tdClasses}>
                  {/* Only the last 4 digits: the preview is a check, not a place to read ID numbers. */}
                  {row.values.id_number ? <Ltr>{`••••••${row.values.id_number.slice(-4)}`}</Ltr> : '—'}
                </td>
                <td className={cn(tdClasses, 'whitespace-nowrap')}>
                  {row.values.hire_date ? <Ltr>{row.values.hire_date}</Ltr> : '—'}
                </td>
                <td className={tdClasses}>
                  {result?.status === 'created' ? (
                    <Link href={PEOPLE_PATHS.employee(result.id)} className="text-primary hover:underline">
                      <Badge tone="success" icon={CircleCheckIcon}>
                        {t('import.state.created')}
                      </Badge>
                    </Link>
                  ) : result?.status === 'failed' ? (
                    <div className="flex flex-col items-start gap-1">
                      <Badge tone="danger" icon={CircleXIcon}>
                        {t('import.state.failed')}
                      </Badge>
                      <span className="text-xs text-danger-fg">{result.message}</span>
                    </div>
                  ) : problems.length > 0 ? (
                    <div className="flex flex-col items-start gap-1">
                      <Badge tone="danger" icon={CircleAlertIcon}>
                        {t('import.state.errors', { n: problems.length })}
                      </Badge>
                      <ul className="text-xs text-danger-fg">
                        {problems.map(([field, key]) => (
                          <li key={field}>
                            {t(`form.field.${field}`)}: {t(key!)}
                          </li>
                        ))}
                      </ul>
                    </div>
                  ) : (
                    <div className="flex flex-col items-start gap-1">
                      <Badge tone="success" icon={CircleCheckIcon}>
                        {t('import.state.ready')}
                      </Badge>
                      {row.warnings.length > 0 ? (
                        <ul className="text-xs text-warning-fg">
                          {row.warnings.map((key) => (
                            <li key={key}>{t(key)}</li>
                          ))}
                        </ul>
                      ) : null}
                    </div>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
