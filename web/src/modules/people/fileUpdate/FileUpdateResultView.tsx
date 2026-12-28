import { DownloadIcon, SaveIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { FormDialog } from '../FormDialog';
import { useVisibleEmployees } from '../employeeDirectory';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import {
  type ChangedRow,
  type FileUpdateChange,
  type FileUpdateResult,
  type FileUpdateRow,
  changesApart,
  clearedValues,
  columnOfField,
  isOutdated,
  rejectedRows,
} from './fileUpdateModel';
import type { FileUpdate } from './useFileUpdate';

/** Step 3: what the file would change, or did: where the salary goes first and apart, the rest, the rejected rows. */
export function FileUpdateResultView({ state, result }: { state: FileUpdate; result: FileUpdateResult }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const [confirming, setConfirming] = useState(false);
  const { pay, other } = changesApart(result);
  const rejected = rejectedRows(result);
  const clearedPay = clearedValues(pay);
  const cleared = clearedPay + clearedValues(other);
  const done = result.committed;
  // The answer has employee numbers only; the names of the people the list gives are put beside them.
  const people = useVisibleEmployees();
  const names = new Map(people.state.status === 'ready' ? people.state.data.items.map((one) => [one.id, pick(one.full_name_ar, one.full_name_en)]) : []);
  const nameOf = (row: FileUpdateRow) => (row.employee_id ? names.get(row.employee_id) : undefined);

  return (
    <div className="flex flex-col gap-5 text-sm">
      {done ? (
        <InlineMessage tone={result.changed > 0 ? 'success' : 'warning'}>
          <p className="font-semibold">{t('fileUpdate.saved', { count: result.changed })}</p>
          {state.confirmed !== null && state.confirmed !== result.changed ? <p>{t('fileUpdate.savedOther')}</p> : null}
        </InlineMessage>
      ) : (
        <InlineMessage tone="info">
          <p className="font-semibold">{t('fileUpdate.changed', { count: result.changed })}</p>
          <p>{t(result.changed > 0 ? 'fileUpdate.nothingSaved' : 'fileUpdate.nothingToSave')}</p>
        </InlineMessage>
      )}
      <p className="text-muted-foreground">
        {t('fileUpdate.unchanged', { count: result.unchanged })} · {t('fileUpdate.rejected', { count: result.rejected })}
      </p>
      {result.refused_columns.length > 0 ? (
        <InlineMessage tone="warning">
          {t('fileUpdate.refusedColumns', { columns: result.refused_columns.map((code) => t(`fileUpdate.column.${code}`)).join(t('fileUpdate.comma')) })}
        </InlineMessage>
      ) : null}
      {pay.length > 0 ? (
        <Rows title={t('fileUpdate.payTitle')} text={done ? null : t('fileUpdate.payText')} rows={pay} warn>
          {(item) => <Changed key={item.row.row} item={item} name={nameOf(item.row)} done={done} />}
        </Rows>
      ) : null}
      {other.length > 0 ? (
        <Rows title={t('fileUpdate.otherTitle')} rows={other}>
          {(item) => <Changed key={item.row.row} item={item} name={nameOf(item.row)} done={done} />}
        </Rows>
      ) : null}
      {!done && result.changed > 0 ? (
        <div>
          <Button type="button" className="max-sm:h-11" disabled={!!state.busy} onClick={() => setConfirming(true)}>
            <SaveIcon aria-hidden="true" />
            {t('fileUpdate.save', { count: result.changed })}
          </Button>
        </div>
      ) : null}
      {rejected.length > 0 ? (
        <Rows
          title={t('fileUpdate.rejectedTitle')}
          text={rejected.some(isOutdated) ? `${t('fileUpdate.rejectedText')} ${t('fileUpdate.outdatedText')}` : t('fileUpdate.rejectedText')}
          action={
            <Button type="button" variant="outline" className="max-sm:h-11" disabled={!!state.busy} onClick={() => void state.downloadRejected()}>
              <DownloadIcon aria-hidden="true" />
              {t('fileUpdate.rejectedDownload')}
            </Button>
          }
          rows={rejected}
        >
          {(row) => (
            <li key={row.row} className="flex flex-col gap-1 px-4 py-3">
              <Who row={row} name={nameOf(row)} />
              {row.problems.map((problem) => (
                <ProblemText key={`${problem.field}.${problem.code}`} {...problem} />
              ))}
            </li>
          )}
        </Rows>
      ) : null}
      {confirming ? (
        <FormDialog
          title={t('fileUpdate.confirm.title', { count: result.changed })}
          description={t('fileUpdate.confirm.text')}
          saving={state.busy === 'commit'}
          failure={null}
          hasErrors={false}
          onClose={() => setConfirming(false)}
          onSubmit={async () => {
            // Whatever the answer is, the page shows it.
            await state.commit();
            setConfirming(false);
            return false;
          }}
          submitLabel={t('fileUpdate.confirm.submit')}
        >
          {pay.length > 0 ? <InlineMessage tone="warning">{t('fileUpdate.confirm.pay', { count: pay.length })}</InlineMessage> : null}
          {cleared > 0 ? (
            <InlineMessage tone="warning">
              {t('fileUpdate.confirm.cleared', { count: cleared })} {clearedPay > 0 ? t('fileUpdate.confirm.clearedPay', { count: clearedPay }) : null}
            </InlineMessage>
          ) : null}
          {result.rejected > 0 ? <p className="text-sm">{t('fileUpdate.confirm.rejected', { count: result.rejected })}</p> : null}
        </FormDialog>
      ) : null}
    </div>
  );
}

/** Rows shown before "show all": the file may have a thousand. Changes of where the salary goes are all shown. */
const FIRST_ROWS = 20;

function Rows<T>({
  title,
  text,
  action,
  rows,
  warn = false,
  children,
}: {
  title: string;
  text?: string | null;
  action?: ReactNode;
  rows: readonly T[];
  warn?: boolean;
  children: (row: T) => ReactNode;
}) {
  const { t } = usePeopleTranslation();
  const heading = useId();
  const [all, setAll] = useState(warn);
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2">
      <h3 id={heading} className="text-base font-semibold">
        {title}
      </h3>
      {text ? <p className={warn ? 'font-medium text-warning-fg' : 'text-muted-foreground'}>{text}</p> : null}
      {action ? <div>{action}</div> : null}
      <ul className={`divide-y divide-border rounded-card border ${warn ? 'border-warning-border' : 'border-border'}`}>
        {(all ? rows : rows.slice(0, FIRST_ROWS)).map(children)}
      </ul>
      {!all && rows.length > FIRST_ROWS ? (
        <div>
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={() => setAll(true)}>
            {t('fileUpdate.showAll', { n: rows.length })}
          </Button>
        </div>
      ) : null}
    </section>
  );
}

function Who({ row, name }: { row: FileUpdateRow; name?: string }) {
  const { t } = usePeopleTranslation();
  return (
    <p className="flex flex-wrap items-baseline gap-x-3">
      {name ? <span className="font-semibold">{name}</span> : null}
      {row.employee_code ? (
        <bdi dir="ltr" className="font-mono break-all">
          {row.employee_code}
        </bdi>
      ) : (
        <span>{t('fileUpdate.noCode')}</span>
      )}
      <span className="text-xs text-muted-foreground">{t('fileUpdate.row', { n: row.row })}</span>
    </p>
  );
}

function Changed({ item: { row, changes }, name, done }: { item: ChangedRow; name?: string; done: boolean }) {
  const { t } = usePeopleTranslation();
  return (
    <li className="flex flex-col gap-2 px-4 py-3">
      <Who row={row} name={name} />
      <dl className="flex flex-col gap-2">
        {changes.map((change) => (
          <div key={change.column} className="grid gap-x-4 gap-y-0.5 sm:grid-cols-3">
            <dt className="text-muted-foreground">{t(`fileUpdate.column.${change.column}`)}</dt>
            <dd className="min-w-0 break-words">
              <span className="text-xs text-muted-foreground">{t(done ? 'fileUpdate.before' : 'fileUpdate.now')}: </span>
              <Value change={change} value={change.old_value} empty={t('fileUpdate.emptyValue')} />
            </dd>
            <dd className="min-w-0 font-medium break-words">
              <span className="text-xs font-normal text-muted-foreground">{t(done ? 'fileUpdate.after' : 'fileUpdate.next')}: </span>
              {change.new_value === null ? (
                <span className="font-semibold text-danger-fg">{t(done ? 'fileUpdate.clearedDone' : 'fileUpdate.clearedValue')}</span>
              ) : (
                <Value change={change} value={change.new_value} />
              )}
            </dd>
          </div>
        ))}
      </dl>
    </li>
  );
}

/** A value as people read it: a listed code by its word, a hidden number left to right, anything else as typed. */
function Value({ change, value, empty }: { change: FileUpdateChange; value: string | null; empty?: string }) {
  const { t } = usePeopleTranslation();
  if (value === null) return <span className="text-muted-foreground italic">{empty}</span>;
  if (change.column === 'EMERGENCY_RELATIONSHIP') return <>{t(`file.emergencyRelationship.${value}`, { defaultValue: value })}</>;
  if (change.column === 'SALARY_DESTINATION') return <>{t(`payrollDetails.destination.${value}`, { defaultValue: value })}</>;
  return <bdi dir={/^[\x20-\x7e]*$/.test(value) ? 'ltr' : undefined}>{value}</bdi>;
}

function ProblemText({ field, code }: { field: string; code: string }) {
  const { t } = usePeopleTranslation();
  const column = columnOfField(field);
  const text =
    field === 'employee_code' || field === 'row'
      ? t([`fileUpdate.problem.${field}.${code}`, 'fileUpdate.problem.code.other'])
      : field === 'stamp'
        ? t('fileUpdate.problem.stamp')
        : `${column ? t(`fileUpdate.column.${column}`) : t('fileUpdate.problem.otherColumn')}: ${t([`fileUpdate.problem.code.${code}`, 'fileUpdate.problem.code.other'])}`;
  return <p className="text-danger-fg">{text}</p>;
}
