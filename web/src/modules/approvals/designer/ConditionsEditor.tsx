import { CheckIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { LoadingSpinner } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { ChipPicker, PeoplePicker } from '@/modules/people/groups/groupUi';
import { ManagerSelect } from '@/modules/people/ManagerSelect';
import { type ConditionModel, type ConditionOp, type ConditionRow, type ConditionRowErrors, listValues, opTakesList, opTakesValue } from '../approvalsForms';
import type { FormField } from '../approvalsTypes';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { ConditionValueInput, allowedOps } from './conditionInputs';
import { type ConditionFact, isWritten, offeredFacts, offeredOps, rowOn } from './conditionFacts';
import { type ConditionCatalogue, type ConditionNames, rowsOfModel, useConditionNames, useConditionWords } from './conditionNames';

const OTHER = '__other';
/** The server takes at most this many conditions in one path, and this many values in one condition. */
const MAX_ROWS = 50;
const MAX_VALUES = 100;

type Words = ReturnType<typeof useConditionWords>;

/**
 * The conditions of a path (T-0236 A2, A2b): each reads as «field operator value», with a pencil to change it. The
 * field comes from the server's list for this request type, the value from the company's own names.
 */
export function ConditionsEditor({
  catalogue,
  condition,
  errors,
  onChange,
}: {
  catalogue: ConditionCatalogue;
  condition: ConditionModel;
  errors: ConditionRowErrors;
  onChange: (condition: ConditionModel) => void;
}) {
  const { t } = useApprovalsTranslation();
  const names = useConditionNames(catalogue, rowsOfModel(condition), { all: true });
  const words = useConditionWords(catalogue, names);
  // A key per row, so a row keeps its own state when one above it is removed.
  const [keys, setKeys] = useState<readonly number[]>(() => (condition.kind === 'simple' ? condition.rows.map((_, index) => index) : []));
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set());

  if (catalogue.status === 'loading') return <LoadingSpinner />;
  if (condition.kind === 'complex') {
    return (
      <>
        <InlineMessage tone="info">{t('chains.complexCondition')}</InlineMessage>
        <p className="text-sm">{words.sentence(condition.raw)}</p>
        <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => onChange({ kind: 'simple', join: 'all', rows: [] })}>
          {t('chains.clearCondition')}
        </Button>
      </>
    );
  }

  const { join, rows } = condition;
  const setRows = (next: ConditionRow[]) => onChange({ kind: 'simple', join, rows: next });
  const toggle = (key: number) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (!next.delete(key)) next.add(key);
      return next;
    });

  function add() {
    const key = Math.max(-1, ...keys) + 1;
    setKeys([...keys, key]);
    setOpen((prev) => new Set([...prev, key]));
    setRows([...rows, { field: '', op: 'eq', value: '' }]);
  }

  return (
    <>
      {catalogue.status === 'failed' ? (
        <InlineMessage tone="warning">
          {t('rd.cond.list_failed')}{' '}
          <Button type="button" size="sm" variant="outline" onClick={catalogue.reload}>
            {t('chains.heads.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? <p className="text-sm text-muted-foreground">{t('chains.noCondition')}</p> : null}
      {rows.length > 1 ? (
        <Field label={t('chains.join')}>
          {(control) => (
            <Select {...control} name="join" value={join} onChange={(e) => onChange({ kind: 'simple', rows, join: e.target.value as 'all' | 'any' })}>
              <option value="all">{t('chains.joinAll')}</option>
              <option value="any">{t('chains.joinAny')}</option>
            </Select>
          )}
        </Field>
      ) : null}
      {rows.length > 0 ? (
        <ul className="flex flex-col divide-y divide-border rounded-input border border-border">
          {rows.map((row, index) => {
            const key = keys[index] ?? index;
            const wrong = errors[index];
            return (
              <li key={key}>
                <Row
                  n={index + 1}
                  row={row}
                  join={index > 0 ? join : null}
                  // A row with a mistake stays open: its message stands at the field.
                  open={open.has(key) || !!(wrong?.field || wrong?.op || wrong?.value)}
                  errors={wrong}
                  catalogue={catalogue}
                  names={names}
                  words={words}
                  onToggle={() => toggle(key)}
                  onChange={(next) => setRows(rows.map((old, i) => (i === index ? next : old)))}
                  onRemove={() => {
                    setKeys(keys.filter((_, i) => i !== index));
                    setRows(rows.filter((_, i) => i !== index));
                  }}
                />
              </li>
            );
          })}
        </ul>
      ) : null}
      {rows.length < MAX_ROWS ? (
        <Button type="button" variant="outline" size="sm" className="self-start" onClick={add}>
          <PlusIcon aria-hidden="true" />
          {t('chains.addCondition')}
        </Button>
      ) : null}
    </>
  );
}

function Row({
  n,
  row,
  join,
  open,
  errors,
  catalogue,
  names,
  words,
  onToggle,
  onChange,
  onRemove,
}: {
  n: number;
  row: ConditionRow;
  /** How it is tied to the condition above it. */
  join: 'all' | 'any' | null;
  open: boolean;
  errors?: ConditionRowErrors[number];
  catalogue: ConditionCatalogue;
  names: ConditionNames;
  words: Words;
  onToggle: () => void;
  onChange: (row: ConditionRow) => void;
  onRemove: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const fact = words.factOf(row);
  const formField = fact ? formFieldOf(fact, catalogue, words) : null;
  const ops = fact ? offeredOps(fact, fact.field_type ? formField : null) : allowedOps(null);
  const said = row.field && row.field !== 'request.' ? words.words(row) : null;
  const error = (text: string | undefined) => (text ? t(text) : undefined);

  function setOp(op: ConditionOp) {
    // One value cannot stand for several: choosing "equals" after "is one of" starts again, unless one was chosen.
    const keeps = opTakesList(op) || !opTakesList(row.op) || listValues(row.value).length <= 1;
    onChange({ ...row, op, value: keeps ? row.value : '' });
  }

  return (
    <fieldset className="flex flex-col gap-3 px-3 py-2">
      <legend className="sr-only">{t('chains.conditionRow', { n })}</legend>
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 text-sm break-words">
          {join ? <span className="text-muted-foreground">{t(`rd.cond.and_or.${join}`)} </span> : null}
          {said ? (
            <>
              <span className="font-medium">{said.name}</span> <span className="text-muted-foreground">{said.op}</span>{' '}
              <span className="font-medium">{said.value}</span>
            </>
          ) : (
            <span className="text-muted-foreground">{t('rd.cond.new_row')}</span>
          )}
        </p>
        <Button type="button" variant="ghost" size="icon" aria-expanded={open} aria-label={t(open ? 'rd.cond.close_row' : 'rd.cond.edit_row', { n })} onClick={onToggle}>
          {open ? <CheckIcon aria-hidden="true" /> : <PencilIcon aria-hidden="true" />}
        </Button>
        <Button type="button" variant="ghost" size="icon" aria-label={t('chains.removeCondition', { n })} onClick={onRemove}>
          <Trash2Icon aria-hidden="true" />
        </Button>
      </div>
      {open ? (
        <div className="grid grid-cols-1 items-start gap-2 pb-2 sm:grid-cols-3">
          <FactPicker n={n} row={row} catalogue={catalogue} words={words} error={error(errors?.field)} onChange={onChange} />
          <Field label={t('chains.conditionOp')} error={error(errors?.op)}>
            {(control) => (
              <Select {...control} name={`condition-op-${n}`} value={row.op} onChange={(e) => setOp(e.target.value as ConditionOp)}>
                {(ops.includes(row.op) ? ops : [row.op, ...ops]).map((op) => (
                  <option key={op} value={op}>
                    {t(`chains.op.${op}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {opTakesValue(row.op) ? (
            <ValueInput n={n} row={row} fact={fact} formField={formField} names={names} error={error(errors?.value)} onChange={(value) => onChange({ ...row, value, ...(fact && isWritten(fact) ? { text: true as const } : {}) })} />
          ) : null}
          {fact?.source === 'EMPLOYEE' && (row.op === 'ne' || row.op === 'not_in') ? (
            <p className="text-xs text-muted-foreground sm:col-span-3">{t('rd.cond.missing_note')}</p>
          ) : null}
        </div>
      ) : null}
    </fieldset>
  );
}

/** The fact in the shape the value inputs of the form fields know; null for an id, a day, a month and a time. */
function formFieldOf(fact: ConditionFact, catalogue: ConditionCatalogue, words: Words): FormField | null {
  const own = fact.field_type ? catalogue.formFields.find((field) => `request.${field.key}` === fact.field) : undefined;
  if (own) return own;
  const base = { key: fact.key, label_ar: fact.label_ar ?? '', label_en: fact.label_en ?? '', required: false };
  const options = fact.options.map(({ code }) => ({ code, label_ar: words.choiceName(fact, code), label_en: words.choiceName(fact, code) }));
  if (fact.field_type) return { ...base, field_type: fact.field_type, options };
  switch (fact.value_type) {
    case 'AMOUNT':
      return { ...base, field_type: 'AMOUNT' };
    case 'NUMBER':
      return { ...base, field_type: 'NUMBER', decimals: 0 };
    case 'SHARE_BP':
      return { ...base, field_type: 'NUMBER', decimals: 2 };
    case 'YES_NO':
      return { ...base, field_type: 'YES_NO' };
    case 'CODE':
      return { ...base, field_type: 'SINGLE_CHOICE', options };
    default:
      return null;
  }
}

/** What the condition looks at, by name; a typed name only where the server takes one. */
function FactPicker({
  n,
  row,
  catalogue,
  words,
  error,
  onChange,
}: {
  n: number;
  row: ConditionRow;
  catalogue: ConditionCatalogue;
  words: Words;
  error?: string;
  onChange: (row: ConditionRow) => void;
}) {
  const { t } = useApprovalsTranslation();
  const known = words.factOf(row);
  const [asked, setAsked] = useState(false);
  const manual = !known && (asked || row.field !== '');
  const offered = offeredFacts(catalogue.kind, catalogue.facts);
  const groups = (['employee', 'request', 'form'] as const).filter((group) => offered[group].length > 0);
  // A stored condition may stand on a fact that is not offered for a new one.
  const listed = !known || groups.some((group) => offered[group].includes(known));

  function choose(path: string) {
    setAsked(path === OTHER);
    const fact = catalogue.facts.find((candidate) => candidate.field === path);
    if (!fact) onChange({ field: path === OTHER ? 'request.' : '', op: row.op, value: '' });
    else onChange(rowOn(fact, offeredOps(fact, fact.field_type ? formFieldOf(fact, catalogue, words) : null), row.op));
  }

  return (
    <div className="flex flex-col gap-2">
      <Field label={t('chains.conditionField')} error={manual ? undefined : error}>
        {(control) => (
          <Select {...control} name={`condition-pick-${n}`} value={manual ? OTHER : row.field} onChange={(event) => choose(event.target.value)}>
            <option value="">{t('rd.paths.pick_field')}</option>
            {known && !listed ? <option value={known.field}>{words.factName(known)}</option> : null}
            {groups.map((group) => (
              <optgroup key={group} label={t(`rd.cond.group.${group}`)}>
                {offered[group].map((fact) => (
                  <option key={fact.field} value={fact.field}>
                    {words.factName(fact)}
                  </option>
                ))}
              </optgroup>
            ))}
            {catalogue.open || manual ? <option value={OTHER}>{t('rd.paths.other_field')}</option> : null}
          </Select>
        )}
      </Field>
      {manual ? (
        <Field label={t('rd.paths.field_name')} hint={t('chains.conditionFieldHint')} error={error}>
          {(control) => (
            <Input {...control} name={`condition-field-${n}`} dir="ltr" autoComplete="off" value={row.field} onChange={(e) => onChange({ ...row, field: e.target.value })} />
          )}
        </Field>
      ) : null}
    </div>
  );
}

const TYPED_INPUT: Partial<Record<ConditionFact['value_type'], 'date' | 'month' | 'time'>> = { DATE: 'date', MONTH: 'month', TIME: 'time' };

function ValueInput({
  n,
  row,
  fact,
  formField,
  names,
  error,
  onChange,
}: {
  n: number;
  row: ConditionRow;
  fact: ConditionFact | null;
  formField: FormField | null;
  names: ConditionNames;
  error?: string;
  onChange: (value: string) => void;
}) {
  const { t } = useApprovalsTranslation();
  const label = t('chains.conditionValue');
  const name = `condition-value-${n}`;
  const several = opTakesList(row.op);

  if (fact?.reference && fact.reference !== 'LOAN') {
    const list = names[fact.reference];
    const ids = listValues(row.value);
    const change = (next: readonly string[]) => onChange(next.join(', '));
    // The lists are for the whole company: an id they do not hold is of something deleted, or out of this reader's sight.
    const unknown = t(list.status === 'loading' ? 'common.loadingMore' : list.status === 'failed' ? 'rd.cond.name_hidden' : 'rd.cond.gone');
    const hint = list.status === 'failed' ? t('rd.audience.list_failed') : undefined;
    if (fact.reference === 'EMPLOYEE') {
      return several ? (
        <PeoplePicker label={label} name={name} ids={ids} known={new Map(list.items.map((item) => [item.id, item.label]))} error={error} max={MAX_VALUES} onChange={change} />
      ) : (
        <ManagerSelect label={label} emptyLabel={t('rd.answer.chooseEmployee')} name={name} value={row.value} error={error} onChange={onChange} />
      );
    }
    if (several) {
      return <ChipPicker label={label} name={name} ids={ids} options={list.items} error={error} hint={hint} max={MAX_VALUES} unknownLabel={unknown} onChange={change} />;
    }
    return (
      <Field label={label} hint={hint} error={error}>
        {(control) => (
          <Select {...control} name={name} value={row.value} onChange={(e) => onChange(e.target.value)}>
            <option value="">{t('rd.answer.choose')}</option>
            {row.value && !list.items.some((item) => item.id === row.value) ? <option value={row.value}>{unknown}</option> : null}
            {list.items.map((item) => (
              <option key={item.id} value={item.id}>
                {item.label}
              </option>
            ))}
          </Select>
        )}
      </Field>
    );
  }
  // A list of numbers stored earlier is changed as it was typed; the editor offers a list for choices only.
  if (formField && !(several && formField.field_type !== 'SINGLE_CHOICE')) {
    return (
      <div className="flex flex-col gap-1">
        <ConditionValueInput key={`${row.field}-${row.op}`} n={n} field={formField} op={row.op} value={row.value} error={error} onChange={onChange} />
        {fact?.value_type === 'SHARE_BP' ? <p className="text-xs text-muted-foreground">{t('rd.cond.percent')}</p> : null}
      </div>
    );
  }
  const type = fact && !several ? TYPED_INPUT[fact.value_type] : undefined;
  return (
    <Field label={label} hint={type ? undefined : t(fact?.value_type === 'AMOUNT' ? 'rd.cond.halalas' : 'chains.conditionValueHint')} error={error}>
      {(control) => <Input {...control} type={type} name={name} autoComplete="off" value={row.value} onChange={(e) => onChange(e.target.value)} />}
    </Field>
  );
}
