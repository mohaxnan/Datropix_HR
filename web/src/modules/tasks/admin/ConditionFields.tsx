import { PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { type ConditionModel, type ConditionOp, type ConditionRow, opTakesValue } from '@/modules/approvals/approvalsForms';
import { usePick } from '@/modules/approvals/approvalsUi';
import { ConditionValueInput, allowedOps } from '@/modules/approvals/designer/conditionInputs';
import { useApprovalsTranslation } from '@/modules/approvals/useApprovalsTranslation';
import { useTasksTranslation } from '../useTasksTranslation';
import type { Source } from './conditionSources';

export const EMPTY_ROW: ConditionRow = { field: '', op: 'eq', value: '' };
const CONDITIONS_MAX = 10;

/**
 * When a step opens, beyond its turn: questions about the request and, after another step, about that step's
 * answers. A part this page has no name for stays as it was until it is removed.
 */
export function ConditionFields({
  model,
  sources,
  loading,
  id,
  error,
  onChange,
}: {
  model: ConditionModel;
  sources: readonly Source[];
  loading: boolean;
  /** Makes the names of the inputs unique in the dialog. */
  id: number;
  error: (path: string) => string | undefined;
  onChange: (model: ConditionModel) => void;
}) {
  const { t } = useTasksTranslation();
  // Rows have no identity of their own: after a removal the inputs start afresh, with the value of their row.
  const [removed, setRemoved] = useState(0);
  if (model.kind === 'complex') {
    return (
      <div className="flex flex-col items-start gap-2">
        <InlineMessage>{t('rule.cond.complex')}</InlineMessage>
        <Button type="button" size="sm" variant="outline" onClick={() => onChange({ kind: 'simple', join: 'all', rows: [] })}>
          {t('rule.cond.replace')}
        </Button>
      </div>
    );
  }
  const { rows, join } = model;
  const setRows = (next: ConditionRow[]) => onChange({ kind: 'simple', join, rows: next });
  return (
    <div className="flex flex-col gap-3">
      {rows.length > 1 ? (
        <Field label={t('rule.cond.join')}>
          {(control) => (
            <Select {...control} name={`join-${id}`} value={join} onChange={(event) => onChange({ ...model, join: event.target.value as 'all' | 'any' })}>
              <option value="all">{t('rule.cond.join_all')}</option>
              <option value="any">{t('rule.cond.join_any')}</option>
            </Select>
          )}
        </Field>
      ) : null}
      {rows.map((row, n) => (
        <Row
          key={`${removed}-${n}`}
          row={row}
          n={n + 1}
          id={id * 100 + n}
          sources={sources}
          loading={loading}
          fieldError={error(`${join}[${n}].field`)}
          valueError={error(`${join}[${n}].value`)}
          onChange={(next) => setRows(rows.map((other, at) => (at === n ? next : other)))}
          onRemove={() => {
            setRemoved(removed + 1);
            setRows(rows.filter((_, at) => at !== n));
          }}
        />
      ))}
      {rows.length < CONDITIONS_MAX && (sources.length > 0 || loading) ? (
        <Button type="button" size="sm" variant="outline" className="self-start" disabled={loading} onClick={() => setRows([...rows, EMPTY_ROW])}>
          <PlusIcon aria-hidden="true" />
          {t(rows.length > 0 ? 'rule.cond.add_more' : 'rule.cond.add')}
        </Button>
      ) : null}
    </div>
  );
}

function Row({
  row,
  n,
  id,
  sources,
  loading,
  fieldError,
  valueError,
  onChange,
  onRemove,
}: {
  row: ConditionRow;
  n: number;
  id: number;
  sources: readonly Source[];
  loading: boolean;
  fieldError?: string;
  valueError?: string;
  onChange: (row: ConditionRow) => void;
  onRemove: () => void;
}) {
  const { t } = useTasksTranslation();
  const { t: ta } = useApprovalsTranslation();
  const pick = usePick();
  const known = sources.find((source) => source.path === row.field);
  const ops = allowedOps(known?.field ?? null);
  const groups = [
    { label: t('rule.cond.from_result'), items: sources.filter((source) => source.path.startsWith('result.')) },
    { label: t('rule.cond.from_request'), items: sources.filter((source) => source.path.startsWith('request.')) },
  ].filter((group) => group.items.length > 0);
  return (
    <div role="group" aria-label={t('rule.cond.row', { n })} className="flex items-start gap-2 rounded-input border border-border p-3">
      <div className="grid min-w-0 flex-1 grid-cols-1 items-start gap-3 sm:grid-cols-3">
        <Field label={t('rule.cond.about')} error={fieldError}>
          {(control) => (
            <Select
              {...control}
              name={`about-${id}`}
              value={row.field}
              onChange={(event) => {
                const next = sources.find((source) => source.path === event.target.value);
                const nextOps = allowedOps(next?.field ?? null);
                onChange({ field: event.target.value, value: '', op: nextOps.includes('gte') ? 'gte' : nextOps[0]! });
              }}
            >
              <option value="">{t('rule.cond.choose')}</option>
              {groups.map((group) => (
                <optgroup key={group.label} label={group.label}>
                  {group.items.map((source) => (
                    <option key={source.path} value={source.path}>
                      {pick(source.field.label_ar, source.field.label_en)}
                    </option>
                  ))}
                </optgroup>
              ))}
              {row.field && !known ? <option value={row.field}>{t(loading ? 'rule.names_loading' : 'rule.cond.unknown')}</option> : null}
            </Select>
          )}
        </Field>
        {known && ops.length > 1 ? (
          <Field label={t('rule.cond.compare')}>
            {(control) => (
              <Select {...control} name={`op-${id}`} value={row.op} onChange={(event) => onChange({ ...row, op: event.target.value as ConditionOp })}>
                {(ops.includes(row.op) ? ops : [row.op, ...ops]).map((op) => (
                  <option key={op} value={op}>
                    {ta(`chains.op.${op}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        {known && opTakesValue(row.op) ? (
          <ConditionValueInput
            // Another question starts the value afresh; the list keeps the focus.
            key={row.field}
            n={id}
            field={known.field}
            op={row.op}
            value={row.value}
            error={valueError}
            dateHint={row.field.startsWith('result.') ? t('rule.cond.date_hint') : undefined}
            onChange={(value) => onChange({ ...row, value })}
          />
        ) : null}
      </div>
      <Button type="button" size="icon" variant="ghost" aria-label={t('rule.cond.remove', { n })} onClick={onRemove}>
        <Trash2Icon aria-hidden="true" />
      </Button>
    </div>
  );
}
