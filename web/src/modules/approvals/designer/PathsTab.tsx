import { ArrowDownIcon, ArrowUpIcon, BotIcon, CircleCheckIcon, LockIcon, PencilLineIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { SaveFailureMessage } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useChainTasks } from '@/modules/tasks/company/ChainTasks';
import { useCompanyTasksTranslation } from '@/modules/tasks/company/useCompanyTasksWords';
import { approvalsApi } from '../approvalsApi';
import { chainInputOf, chainOrder, conditionModel, reorderPlan, shadowedChains } from '../approvalsForms';
import {
  type Chain,
  DEVICE_BINDING_TYPE_CODE,
  type FormField,
  type StepSpec,
  approvesWithoutPerson,
  isAutomaticActor,
  isMoneyType,
} from '../approvalsTypes';
import { Badge, TableRegion, tdClasses, thClasses, useChainName, usePick, useStepActorLabel } from '../approvalsUi';
import { ChainDialog } from '../ChainDialog';
import { useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { DepartmentHeadNotice } from './DepartmentHeadNotice';
import { CONDITION_TYPES, chainsUsingField } from './formModel';
import type { DesignerContext } from './RequestTypeDesigner';

/** 409 `expected_version` STALE_VERSION: the path changed since this screen read it. */
function isStale(failure: ApiFailure): boolean {
  return failure.details.some((detail) => detail.field === 'expected_version' && detail.code === 'STALE_VERSION');
}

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
  const { type, chains, form, unusedFields, setChains, reloadChains, notify } = context;
  const { roles } = useDirectory();
  const actor = useStepActorLabel(roles);
  const chainName = useChainName();
  const fields = conditionFields(form?.fields ?? []);
  const sentence = useConditionSentence(form?.fields ?? unusedFields);
  // A path saved while a built-in type still took fields (q1180-1): say that its condition asks for one nobody fills in.
  const asksUnused = (chain: Chain) => unusedFields.some((field) => field.key && chainsUsingField([chain], field.key).length > 0);
  const client = useApiClient();
  const [editing, setEditing] = useState<Chain | 'new' | null>(null);
  const [moving, setMoving] = useState(false);
  const [moveFailure, setMoveFailure] = useState<ApiFailure | 'blocked' | 'stale' | null>(null);
  const [moved, setMoved] = useState<string | null>(null);
  const list = chainOrder(chains);
  const { t: taskWords } = useCompanyTasksTranslation();
  const afterTasks = useChainTasks(type.id, chains, notify);
  // An active path without a condition catches every request; without one the engine's own fallback applies.
  const headPaths = list.filter((chain) => chain.active && chain.steps.some((step) => step.actor === 'DEPARTMENT_HEAD')).map((chain) => chainName(chain.name));
  const hasCatchAll = chains.some((chain) => chain.active && !chain.condition);
  const shadowed = new Set(shadowedChains(chains));
  const binding = type.code === DEVICE_BINDING_TYPE_CODE;
  const bindingAuto = binding && chains.some((chain) => chain.active && approvesWithoutPerson(chain.steps));

  const stepLine = (step: StepSpec) =>
    isAutomaticActor(step.actor)
      ? t('chains.automatic.short')
      : step.sla_days > 0
        ? t('rd.step.timeout', { count: step.sla_days, action: t(`timeout.${step.on_timeout}`) })
        : t('detail.stepNoSla');

  /** One place earlier or later: the saves run one after the other; the list follows each answer of the server. */
  async function move(chain: Chain, delta: -1 | 1) {
    const plan = reorderPlan(chains, chain.id, delta);
    setMoveFailure(null);
    setMoved(null);
    if (!plan) {
      setMoveFailure('blocked');
      return;
    }
    setMoving(true);
    let current = [...chains];
    let failed = false;
    for (const change of plan) {
      const saved = current.find((candidate) => candidate.id === change.id)!;
      // The version this screen read (q569-1): a path someone else changed meanwhile is never overwritten.
      const outcome = await callApi(() => approvalsApi.updateChain(client, saved.id, chainInputOf(saved, change.priority), saved.version));
      if (!outcome.ok) {
        setMoveFailure(isStale(outcome.failure) ? 'stale' : outcome.failure);
        failed = true;
        break;
      }
      current = current.map((candidate) => (candidate.id === outcome.data.id ? outcome.data : candidate));
    }
    // Whatever the server took is shown, even after a failure half-way (the order stays valid: numbers never clash).
    setChains(current);
    setMoving(false);
    if (failed) return;
    const place = chainOrder(current).findIndex((candidate) => candidate.id === chain.id) + 1;
    setMoved(t('chains.order.moved', { name: chainName(chain.name), n: place }));
  }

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
      {bindingAuto ? <InlineMessage tone="warning">{t('chains.bindingAutoPaths')}</InlineMessage> : null}
      {fields.length > 0 ? <p className="text-xs text-muted-foreground">{t('rd.paths.fields_hint')}</p> : null}
      {shadowed.size > 0 ? <InlineMessage tone="warning">{t('chains.order.shadowed', { count: shadowed.size })}</InlineMessage> : null}
      {moveFailure === 'blocked' ? (
        <InlineMessage tone="danger">{t('chains.order.blocked')}</InlineMessage>
      ) : moveFailure === 'stale' ? (
        <InlineMessage tone="warning" role="alert">
          {t('chains.order.stale')}{' '}
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              setMoveFailure(null);
              reloadChains();
            }}
          >
            {t('chains.order.reload')}
          </Button>
        </InlineMessage>
      ) : moveFailure ? (
        <SaveFailureMessage failure={moveFailure} />
      ) : null}
      {afterTasks?.failed}
      <div role="status" aria-live="polite" className="sr-only">
        {moved}
      </div>
      <TableRegion label={t('chains.caption')}>
        <table className="w-full text-sm">
          <caption className="sr-only">{t('chains.caption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('chains.col.order')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.name')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.condition')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.steps')}</th>
              {afterTasks ? <th scope="col" className={thClasses}>{taskWords('path.column')}</th> : null}
              <th scope="col" className={thClasses}>{t('chains.col.state')}</th>
              <th scope="col" className={thClasses}>{t('chains.col.actions')}</th>
            </tr>
          </thead>
          <tbody>
            {list.map((chain, index) => (
              <tr key={chain.id} className="border-t border-border">
                <td className={tdClasses}>
                  <div className="flex items-center gap-1">
                    <span className="min-w-6 tabular-nums">{index + 1}</span>
                    {/* Vertical arrows: earlier / later in the order — not mirrored in RTL (ux/05 §2). */}
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      aria-label={t('chains.order.up', { name: chainName(chain.name) })}
                      disabled={moving || index === 0}
                      onClick={() => void move(chain, -1)}
                    >
                      <ArrowUpIcon aria-hidden="true" />
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      aria-label={t('chains.order.down', { name: chainName(chain.name) })}
                      disabled={moving || index === list.length - 1}
                      onClick={() => void move(chain, 1)}
                    >
                      <ArrowDownIcon aria-hidden="true" />
                    </Button>
                  </div>
                </td>
                <th scope="row" className={thClasses}>
                  {chainName(chain.name)}
                  {shadowed.has(chain.id) ? <span className="block text-xs font-normal text-warning-fg">{t('chains.order.neverApplies')}</span> : null}
                </th>
                <td className={`${tdClasses} max-w-xs`}>
                  {sentence(chain.condition)}
                  {asksUnused(chain) ? <span className="block text-xs text-warning-fg">{t('rd.paths.unused_field')}</span> : null}
                </td>
                <td className={tdClasses}>
                  <ol className="flex list-inside list-decimal flex-col gap-1">
                    {chain.steps.map((step, stepIndex) => (
                      <li key={stepIndex}>
                        {isAutomaticActor(step.actor) ? <BotIcon className="me-1 inline size-3.5 align-text-bottom" aria-hidden="true" /> : null}
                        {actor(step)}
                        <span className="block text-xs text-muted-foreground">{stepLine(step)}</span>
                      </li>
                    ))}
                  </ol>
                </td>
                {afterTasks ? <td className={tdClasses}>{afterTasks.cell(chain)}</td> : null}
                <td className={tdClasses}>
                  {chain.active ? (
                    <Badge tone="success" icon={CircleCheckIcon}>
                      {t('chains.state.published')}
                    </Badge>
                  ) : (
                    <Badge tone="muted" icon={PencilLineIcon}>
                      {t('chains.state.draft')}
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
              <th scope="row" className={thClasses} colSpan={afterTasks ? 6 : 5}>
                {t('rd.paths.fallback')}
              </th>
            </tr>
            )}
          </tbody>
        </table>
      </TableRegion>
      <p className="text-xs text-muted-foreground">{t('rd.step.self_skip')}</p>
      {afterTasks?.drawer}
      {editing ? (
        <ChainDialog
          typeId={type.id}
          chain={editing === 'new' ? null : editing}
          existing={chains}
          formFields={fields}
          money={isMoneyType(type)}
          binding={binding}
          onClose={() => setEditing(null)}
          onSaved={(chain) => saved(chain, editing === 'new')}
          onReload={() => {
            setEditing(null);
            reloadChains();
          }}
        />
      ) : null}
    </div>
  );
}
