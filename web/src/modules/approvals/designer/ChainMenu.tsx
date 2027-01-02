import { EllipsisVerticalIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { isStaleVersion } from '@/modules/people/job/jobForm';
import { approvalsApi } from '../approvalsApi';
import { NAME_MAX, isLastFallback, nameError } from '../approvalsForms';
import type { Chain } from '../approvalsTypes';
import { FormDialog, useChainName } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

/** More of a path: copy it, or remove it for good. */
export function ChainMenu({
  chain,
  chains,
  onCopied,
  onRemoved,
  onReload,
}: {
  chain: Chain;
  chains: readonly Chain[];
  onCopied: (copy: Chain) => void;
  onRemoved: () => void;
  onReload: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const chainName = useChainName();
  const [dialog, setDialog] = useState<'copy' | 'remove' | null>(null);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button type="button" size="icon" variant="ghost" aria-label={t('chains.more', { name: chainName(chain.name) })}>
            <EllipsisVerticalIcon aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onSelect={() => setDialog('copy')}>{t('chains.copy.action')}</DropdownMenuItem>
          <DropdownMenuItem onSelect={() => setDialog('remove')}>{t('chains.remove.action')}</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {dialog === 'copy' ? (
        <CopyDialog
          chain={chain}
          onClose={() => setDialog(null)}
          onCopied={(copy) => {
            setDialog(null);
            onCopied(copy);
          }}
        />
      ) : null}
      {dialog === 'remove' ? <RemoveDialog chain={chain} last={isLastFallback(chains, chain)} onClose={() => setDialog(null)} onRemoved={onRemoved} onReload={onReload} /> : null}
    </>
  );
}

function CopyDialog({ chain, onClose, onCopied }: { chain: Chain; onClose: () => void; onCopied: (copy: Chain) => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const chainName = useChainName();
  const [name, setName] = useState(() => t('chains.copy.name', { name: chainName(chain.name) }).slice(0, NAME_MAX));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** A copy is checked like a new path: a stored step, condition or action that is refused today stops it. */
  const refused = !!failure?.details.some(({ field }) => /^(steps|condition|after_actions)\b/.test(field));

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = nameError(name);
    setError(found ?? null);
    if (found) return true;
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.copyChain(client, chain.id, name.trim()));
    setSaving(false);
    if (outcome.ok) {
      onCopied(outcome.data);
      return false;
    }
    setFailure(outcome.failure);
    const named = outcome.failure.details.some(({ field }) => field === 'name');
    if (named) setError('approvals:form.invalid');
    return named;
  }

  return (
    <FormDialog
      title={t('chains.copy.title', { name: chainName(chain.name) })}
      description={t('chains.copy.text')}
      saving={saving}
      failure={refused ? null : failure}
      hasErrors={error !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('chains.copy.action')}
    >
      {refused ? (
        <InlineMessage tone="danger" role="alert">
          {t('chains.copy.refused')}
        </InlineMessage>
      ) : null}
      <Field label={t('chains.field.name')} required error={error ? t(error) : undefined}>
        {(control) => <Input {...control} name="name" maxLength={NAME_MAX} value={name} onChange={(event) => setName(event.target.value)} />}
      </Field>
    </FormDialog>
  );
}

function RemoveDialog({ chain, last, onClose, onRemoved, onReload }: { chain: Chain; last: boolean; onClose: () => void; onRemoved: () => void; onReload: () => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const chainName = useChainName();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const stale = !!failure && isStaleVersion(failure.details);
  const refused = last || !!failure?.details.some(({ code }) => code === 'LAST_FALLBACK');

  async function submit(): Promise<boolean> {
    setFailure(null);
    setSaving(true);
    const outcome = await callApi(async () => {
      const result = await approvalsApi.removeChain(client, chain.id, chain.version);
      return { ...result, data: result.response.ok ? true : undefined };
    });
    setSaving(false);
    if (outcome.ok) onRemoved();
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('chains.remove.title', { name: chainName(chain.name) })}
      description={refused ? undefined : t('chains.remove.text')}
      saving={saving}
      failure={stale || refused ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('chains.remove.action')}
      submitVariant="destructive"
      hideSubmit={refused || stale}
      dismissLabel={refused ? t('common.close') : undefined}
    >
      {refused ? <InlineMessage tone="warning">{t('chains.remove.last')}</InlineMessage> : null}
      {stale ? (
        <InlineMessage tone="warning" role="alert">
          {t('chains.remove.stale')}{' '}
          <Button type="button" size="sm" variant="outline" onClick={onReload}>
            {t('chains.order.reload')}
          </Button>
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
