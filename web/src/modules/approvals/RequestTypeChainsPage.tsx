import { ArrowRightIcon, CircleCheckIcon, CircleMinusIcon, RouteIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, ErrorState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { conditionModel } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import type { Chain } from './approvalsTypes';
import { Badge, Ltr, Notice, TableRegion, tdClasses, thClasses, usePick, useStepActorLabel } from './approvalsUi';
import { ChainDialog } from './ChainDialog';
import { APPROVALS_PATHS } from './paths';
import { useDirectory } from './pickers';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** The condition as a sentence ("Applies when all of: request.days greater than 5, …"). */
function useConditionSentence() {
  const { t } = useApprovalsTranslation();
  return (condition: Chain['condition']): string => {
    const model = conditionModel(condition as Record<string, unknown> | null);
    if (model.kind === 'complex') return t('chains.complexCondition');
    if (model.rows.length === 0) return t('chains.noCondition');
    const parts = model.rows.map((row) => [row.field, t(`chains.op.${row.op}`), row.value].filter(Boolean).join(' '));
    return t(model.join === 'all' ? 'chains.sentenceAll' : 'chains.sentenceAny', { conditions: parts.join('، ') });
  };
}

/** `/admin/request-types/<id>` — the approval paths of one request type, highest priority first. */
export function RequestTypeChainsPage({ id }: { id: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const chains = useApiLoad(() => approvalsApi.listChains(client, id), [client, id]);
  const { roles } = useDirectory();
  const actor = useStepActorLabel(roles);
  const sentence = useConditionSentence();
  const [editing, setEditing] = useState<Chain | 'new' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (!permissions.can(PERMISSION.approvalsTypeManage)) {
    return (
      <>
        <PageHeader title={t('types.title')} />
        <DeniedState />
      </>
    );
  }
  if (types.state.status === 'loading' || chains.state.status === 'loading') return <LoadingState lines={6} />;
  if (types.state.status === 'failed') return <ApiFailureState failure={types.state.failure} onRetry={types.reload} />;
  const type = types.state.data.items.find((candidate) => candidate.id === id);
  if (!type) return <ErrorState code="NOT_FOUND" title={t('chains.typeNotFound')} />;
  if (chains.state.status === 'failed') return <ApiFailureState failure={chains.state.failure} onRetry={chains.reload} />;

  const list = [...chains.state.data.items].sort((a, b) => b.priority - a.priority);
  const name = pick(type.name_ar, type.name_en);

  function saved(chain: Chain, isNew: boolean) {
    setEditing(null);
    setNotice(isNew ? t('chains.created') : t('chains.saved'));
    if (chains.state.status !== 'ready') return chains.reload();
    const items = isNew ? [...chains.state.data.items, chain] : chains.state.data.items.map((c) => (c.id === chain.id ? chain : c));
    chains.setData({ ...chains.state.data, items });
  }

  return (
    <>
      <Link href={APPROVALS_PATHS.types} className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('chains.back')}
      </Link>
      <PageHeader
        title={t('chains.title', { name })}
        subtitle={<Ltr>{type.code}</Ltr>}
        actions={
          <Button type="button" onClick={() => setEditing('new')}>
            <PlusIcon aria-hidden="true" />
            {t('chains.add')}
          </Button>
        }
      />
      <InlineMessage tone="info" className="mb-4">
        {t('chains.rule')}
      </InlineMessage>
      <Notice text={notice} />
      {list.length === 0 ? (
        <EmptyState icon={RouteIcon} title={t('chains.emptyTitle')} description={t('chains.empty')} />
      ) : (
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
                    {chain.name}
                  </th>
                  <td className={`${tdClasses} max-w-xs`}>{sentence(chain.condition)}</td>
                  <td className={tdClasses}>
                    <ol className="list-inside list-decimal">
                      {chain.steps.map((step, index) => (
                        <li key={index}>{actor(step)}</li>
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
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      aria-label={t('chains.edit', { name: chain.name })}
                      onClick={() => setEditing(chain)}
                    >
                      {t('common.edit')}
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      {editing ? (
        <ChainDialog
          typeId={id}
          chain={editing === 'new' ? null : editing}
          existing={chains.state.data.items}
          onClose={() => setEditing(null)}
          onSaved={(chain) => saved(chain, editing === 'new')}
        />
      ) : null}
    </>
  );
}
