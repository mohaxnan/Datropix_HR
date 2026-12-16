import { CircleCheckIcon, CircleMinusIcon, LockIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { conditionModel } from '../approvalsForms';
import { type Chain, type FormField, type StepSpec, isMoneyType } from '../approvalsTypes';
import { Badge, TableRegion, tdClasses, thClasses, useChainName, usePick, useStepActorLabel } from '../approvalsUi';
import { ChainDialog } from '../ChainDialog';
import { useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { DepartmentHeadNotice } from './DepartmentHeadNotice';
import { CONDITION_TYPES } from './formModel';
import type { DesignerContext } from './RequestTypeDesigner';

/** The form fields a condition may use (saved, ⓒ types). */
export function conditionFields(fields: readonly FormField[]): FormField[] {
  return fields.filter((field) => field.key && CONDITION_TYPES.has(field.field_type));
}

/** The condition as a sentence, with form-field names instead of `request.f2` where known. */
function useConditionSentence(fields: readonly FormField[]) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  return (condition: Chain['condition']): string => {
    const model = conditionModel(condition as Record<string, unknown> | null);
    if (model.kind === 'complex') return t('chains.complexCondition');
    if (model.rows.length === 0) return t('chains.noCondition');
    const parts = model.rows.map((row) => {
      const key = row.field.startsWith('request.') ? row.field.slice('request.'.length) : null;
      const field = key ? fields.find((candidate) => candidate.key === key) : undefined;
      const name = field ? t('rd.paths.form_field', { label: pick(field.label_ar, field.label_en) }) : row.field;
      let value = row.value;
      if (field?.field_type === 'AMOUNT' && /^-?\d+$/.test(row.value)) value = (Number(row.value) / 100).toFixed(2);
      if (field && (field.field_type === 'SINGLE_CHOICE' || field.field_type === 'MULTI_CHOICE')) {
        value = row.value
          .split(/[,،]\s*/)
          .map((code) => {
            const option = field.options?.find((candidate) => candidate.code === code.trim());
            return option ? pick(option.label_ar, option.label_en) : code;
          })
          .join('، ');
      }
      if (field?.field_type === 'YES_NO') value = row.value === 'true' ? t('rd.answer.yes') : row.value === 'false' ? t('rd.answer.no') : row.value;
      return [name, t(`chains.op.${row.op}`), value].filter(Boolean).join(' ');
    });
    return t(model.join === 'all' ? 'chains.sentenceAll' : 'chains.sentenceAny', { conditions: parts.join('، ') });
  };
}

/**
 * Tab «مسارات الموافقة» (spec 10 §3.4 = 05 §2 + form fields in conditions): the paths by priority, then the
 * fixed last row «إذا لم ينطبق أي مسار» (HR admin). Each step shows its time limit and what happens after it.
 */
export function PathsTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const { type, chains, form, setChains, notify } = context;
  const { roles } = useDirectory();
  const actor = useStepActorLabel(roles);
  const chainName = useChainName();
  const fields = conditionFields(form?.fields ?? []);
  const sentence = useConditionSentence(form?.fields ?? []);
  const [editing, setEditing] = useState<Chain | 'new' | null>(null);
  const list = [...chains].sort((a, b) => b.priority - a.priority);
  // An active path without a condition catches every request; without one the engine's own fallback applies.
  const headPaths = list.filter((chain) => chain.active && chain.steps.some((step) => step.actor === 'DEPARTMENT_HEAD')).map((chain) => chainName(chain.name));
  const hasCatchAll = chains.some((chain) => chain.active && !chain.condition);

  const stepLine = (step: StepSpec) =>
    step.sla_days > 0
      ? t('rd.step.timeout', { count: step.sla_days, action: t(`timeout.${step.on_timeout}`) })
      : t('detail.stepNoSla');

  function saved(chain: Chain, isNew: boolean) {
    setEditing(null);
    notify(isNew ? t('chains.created') : t('chains.saved'));
    setChains(isNew ? [...chains, chain] : chains.map((c) => (c.id === chain.id ? chain : c)));
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <InlineMessage tone="info" className="flex-1">
          {t('chains.rule')}
        </InlineMessage>
        <Button type="button" onClick={() => setEditing('new')}>
          <PlusIcon aria-hidden="true" />
          {t('chains.add')}
        </Button>
      </div>
      {headPaths.length > 0 ? <DepartmentHeadNotice paths={headPaths} /> : null}
      {isMoneyType(type) ? <InlineMessage tone="info">{t('chains.moneyNote')}</InlineMessage> : null}
      {fields.length > 0 ? <p className="text-xs text-muted-foreground">{t('rd.paths.fields_hint')}</p> : null}
      <TableRegion label={t('chains.caption')}>
        <table className="w-full text-sm">
          <caption className="sr-only">{t('chains.caption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('chains.col.priority')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.name')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.condition')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.steps')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.state')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.actions')}</th>
            </tr>
          </thead>
          <tbody>
            {list.map((chain) => (
              <tr key={chain.id} className="border-t border-border">
                <td className={`${tdClasses} tabular-nums`}>{chain.priority}</td>
                <th scope="row" className={thClasses}>
                  {chainName(chain.name)}
                </th>
                <td className={`${tdClasses} max-w-xs`}>{sentence(chain.condition)}</td>
                <td className={tdClasses}>
                  <ol className="flex list-inside list-decimal flex-col gap-1">
                    {chain.steps.map((step, index) => (
                      <li key={index}>
                        {actor(step)}
                        <span className="block text-xs text-muted-foreground">{stepLine(step)}</span>
                      </li>
                    ))}
                  </ol>
                </td>
                <td className={tdClasses}>
                  {chain.active ? (
                    <Badge tone="success" icon={CircleCheckIcon}>
                      {t('chains.active')}
                    </Badge>
                  ) : (
                    <Badge tone="muted" icon={CircleMinusIcon}>
                      {t('chains.inactive')}
                    </Badge>
                  )}
                </td>
                <td className={tdClasses}>
                  <Button type="button" size="sm" variant="outline" aria-label={t('chains.edit', { name: chainName(chain.name) })} onClick={() => setEditing(chain)}>
                    {t('common.edit')}
                  </Button>
                </td>
              </tr>
            ))}
            {hasCatchAll ? null : (
            <tr className="border-t border-border bg-muted">
              <td className={tdClasses}>
                <LockIcon className="size-4 text-muted-foreground" aria-hidden="true" />
                <span className="sr-only">{t('rd.paths.fixed')}</span>
              </td>
              <th scope="row" className={thClasses} colSpan={5}>
                {t('rd.paths.fallback')}
              </th>
            </tr>
            )}
          </tbody>
        </table>
      </TableRegion>
      <p className="text-xs text-muted-foreground">{t('rd.step.self_skip')}</p>
      {editing ? (
        <ChainDialog
          typeId={type.id}
          chain={editing === 'new' ? null : editing}
          existing={chains}
          formFields={fields}
          money={isMoneyType(type)}
          onClose={() => setEditing(null)}
          onSaved={(chain) => saved(chain, editing === 'new')}
        />
      ) : null}
    </div>
  );
}
