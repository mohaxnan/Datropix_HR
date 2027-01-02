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
  noPersonAfter,
  silenceRefused,
  stepRules,
  subjectTold,
  timeoutInForce,
} from '../approvalsTypes';
import { Badge, StepRulesNote, TableRegion, tdClasses, thClasses, useChainName, usePersonLabel, useStepActorLabel } from '../approvalsUi';
import { ChainDialog } from '../ChainDialog';
import { useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { useActionLine } from './AfterActionsEditor';
import { ChainMenu } from './ChainMenu';
import { DepartmentHeadNotice } from './DepartmentHeadNotice';
import { rowsOfModel, useConditionCatalogue, useConditionNames, useConditionWords, withUnusedFields } from './conditionNames';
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

/**
 * Tab «مسارات الموافقة» (spec 10 §3.4 = 05 §2 + form fields in conditions): the paths by priority, then the
 * fixed last row «إذا لم ينطبق أي مسار» (HR admin). Each step shows its time limit and what happens after it.
 */
export function PathsTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const { type, chains, form, unusedFields, setChains, reloadChains, notify } = context;
  const { roles } = useDirectory();
  const actor = useStepActorLabel(roles);
  const actionLine = useActionLine(roles, subjectTold(type));
  const rules = stepRules(type, form?.fields ?? []);
  const chainName = useChainName();
  const person = usePersonLabel();
  const fields = conditionFields(form?.fields ?? []);
  const catalogue = useConditionCatalogue(type, fields);
  const wording = withUnusedFields(catalogue, unusedFields);
  const names = useConditionNames(wording, chains.flatMap((chain) => rowsOfModel(conditionModel(chain.condition as Record<string, unknown> | null, { lists: true }))));
  const { sentence } = useConditionWords(wording, names);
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

  const stepLine = (step: StepSpec, chain: Chain, index: number) =>
    isAutomaticActor(step.actor)
      ? t('chains.automatic.short')
      : step.sla_days > 0
        ? t('rd.step.timeout', {
            count: step.sla_days,
            action:
              step.on_timeout === 'REASSIGN'
                ? t('chains.reassignNamed', { name: actor({ ...step, actor: 'PERSON', membership_id: step.reassign_to_membership_id }, chain.people) })
                : t(`timeout.${timeoutInForce(step.on_timeout, noPersonAfter(chain.steps, index), rules)}`),
          })
        : t('detail.stepNoSla');

  /** What of a step no longer stands: a time limit that would pass it, or somebody who has left. */
  const stepWarnings = (step: StepSpec, chain: Chain, index: number): string[] => {
    const refused = isAutomaticActor(step.actor) || step.sla_days === 0 ? null : silenceRefused(step.on_timeout, noPersonAfter(chain.steps, index), rules);
    const named = [step.actor === 'PERSON' ? step.membership_id : null, step.on_timeout === 'REASSIGN' ? step.reassign_to_membership_id : null];
    const left = chain.people.filter((one) => !one.active && named.includes(one.membership_id));
    return [
      ...(refused ? [t('chains.silence.list', { choice: t(`timeout.${step.on_timeout}`), why: t(`chains.silence.why.${refused}`) })] : []),
      ...left.map((one) => (one.person ? t('chains.left.named', { name: person(one.person) }) : t('chains.left.unnamed'))),
    ];
  };

  /** Whom an action names although he is no active user any more: he is told nothing. */
  const leftOfActions = (chain: Chain) =>
    chain.people.filter((one) => !one.active && chain.after_actions.some((action) => action.to.membership_ids?.includes(one.membership_id)));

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
      const outcome = await callApi(() => approvalsApi.updateChain(client, saved.id, chainInputOf(saved, change.priority, rules), saved.version));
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
      <StepRulesNote rules={rules} />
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
                  {catalogue.status === 'loading' && chain.condition ? t('common.loadingMore') : sentence(chain.condition)}
                  {asksUnused(chain) ? <span className="block text-xs text-warning-fg">{t('rd.paths.unused_field')}</span> : null}
                </td>
                <td className={`${tdClasses} min-w-48`}>
                  <ol className="flex list-inside list-decimal flex-col gap-1">
                    {chain.steps.map((step, stepIndex) => (
                      <li key={stepIndex}>
                        {isAutomaticActor(step.actor) ? <BotIcon className="me-1 inline size-3.5 align-text-bottom" aria-hidden="true" /> : null}
                        {actor(step, chain.people)}
                        <span className="block text-xs text-muted-foreground">{stepLine(step, chain, stepIndex)}</span>
                        {stepWarnings(step, chain, stepIndex).map((warning) => (
                          <span key={warning} className="block text-xs text-warning-fg">
                            {warning}
                          </span>
                        ))}
                      </li>
                    ))}
                  </ol>
                  {chain.after_actions.length > 0 ? (
                    <div className="mt-2 border-t border-border pt-2 text-xs">
                      <p className="font-medium">{t('chains.after.short')}</p>
                      <ul className="flex flex-col gap-1 text-muted-foreground">
                        {chain.after_actions.map((action, actionIndex) => (
                          <li key={actionIndex}>{actionLine(action, chain.people)}</li>
                        ))}
                      </ul>
                      {leftOfActions(chain).map((one) => (
                        <p key={one.membership_id} className="text-warning-fg">
                          {t('chains.after.left', { name: one.person ? person(one.person) : t('chains.after.somebody') })}
                        </p>
                      ))}
                    </div>
                  ) : null}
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
                  <div className="flex items-center gap-1">
                    <Button type="button" size="sm" variant="outline" aria-label={t('chains.edit', { name: chainName(chain.name) })} onClick={() => setEditing(chain)}>
                      {t('common.edit')}
                    </Button>
                    <ChainMenu
                      chain={chain}
                      chains={chains}
                      onCopied={(copy) => {
                        setChains([...chains, copy]);
                        notify(t('chains.copy.done', { name: chainName(copy.name) }));
                      }}
                      onRemoved={() => {
                        setChains(chains.filter((one) => one.id !== chain.id));
                        notify(t('chains.remove.done', { name: chainName(chain.name) }));
                      }}
                      onReload={reloadChains}
                    />
                  </div>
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
          catalogue={catalogue}
          rules={rules}
          binding={binding}
          told={subjectTold(type)}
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
