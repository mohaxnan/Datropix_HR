import { ArrowDownIcon, ArrowUpIcon, CirclePlayIcon, PlusIcon, XIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { Chain } from '@/modules/approvals/approvalsTypes';
import { moveItem } from '@/modules/approvals/approvalsForms';
import { useChainName } from '@/modules/approvals/approvalsUi';
import { RuleFailure } from '../admin/RuleDialog';
import { SideForm } from './SideForm';
import { TaskDrawer } from './TaskDrawer';
import { type ChainTasks, type CompanyTask, PATH_MAX, companyTasksApi, groupsOf, isGone } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** What the paths of a request type open after the approval. Null for somebody who may not change tasks. */
export function useChainTasks(typeId: string, chains: readonly Chain[], notify: (text: string) => void) {
  const { t } = useCompanyTasksWords();
  const chainName = useChainName();
  const client = useApiClient();
  const may = usePermissions().can(PERMISSION.taskRuleManage);
  // A path that was just added is not in the answer before it.
  const known = chains
    .map((chain) => chain.id)
    .sort()
    .join();
  const load = useApiLoad(async () => (may ? companyTasksApi.ofType(client, typeId) : { data: { items: [] }, response: new Response() }), [client, typeId, may, known]);
  const [editing, setEditing] = useState<Chain | null>(null);
  if (!may) return null;
  const items = load.state.status === 'ready' ? load.state.data.items : [];
  const of = (chain: Chain): ChainTasks =>
    items.find((item) => item.chain_id === chain.id) ?? { chain_id: chain.id, chain_name: chain.name, chain_active: chain.active, tasks: [], version: 0 };

  const drawer: ReactNode = editing ? (
    <ChainTasksDrawer
      path={of(editing)}
      onClose={() => setEditing(null)}
      onReload={() => {
        setEditing(null);
        load.reload();
      }}
      onSaved={(saved) => {
        setEditing(null);
        load.setData({ items: items.some((item) => item.chain_id === saved.chain_id) ? items.map((item) => (item.chain_id === saved.chain_id ? saved : item)) : [...items, saved] });
        notify(t('path.saved', { name: chainName(saved.chain_name) }));
      }}
    />
  ) : null;
  return {
    drawer,
    failed: load.state.status === 'failed' ? <LoadFailed onRetry={load.reload} /> : null,
    cell: (chain: Chain) => <ChainTasksCell chain={chain} status={load.state.status} path={of(chain)} onEdit={() => setEditing(chain)} />,
  };
}

function LoadFailed({ onRetry }: { onRetry: () => void }) {
  const { t } = useCompanyTasksWords();
  return (
    <InlineMessage tone="warning">
      {t('path.failed')}{' '}
      <Button type="button" size="sm" variant="outline" onClick={onRetry}>
        {t('path.retry')}
      </Button>
    </InlineMessage>
  );
}

function ChainTasksCell({ chain, status, path, onEdit }: { chain: Chain; status: LoadState<unknown>['status']; path: ChainTasks; onEdit: () => void }) {
  const { t, name } = useCompanyTasksWords();
  const chainName = useChainName();
  if (status === 'loading') return <span className="text-muted-foreground">{t('path.loading')}</span>;
  // Said once above the table; nothing is claimed here.
  if (status === 'failed') return <span className="text-muted-foreground">-</span>;
  const some = path.tasks.length > 0;
  return (
    <div className="flex flex-col items-start gap-2">
      {some ? (
        <ol className="flex list-inside list-decimal flex-col gap-1">
          {path.tasks.map((task) => (
            <li key={task.id} className="wrap-anywhere">
              {name(task)}
              {task.active ? null : <span className="text-xs text-muted-foreground"> ({t('off')})</span>}
            </li>
          ))}
        </ol>
      ) : (
        <span className="text-muted-foreground">{t('path.none')}</span>
      )}
      <Button type="button" size="sm" variant="outline" aria-label={t(some ? 'path.edit_named' : 'path.add_named', { name: chainName(chain.name) })} onClick={onEdit}>
        {some ? null : <PlusIcon aria-hidden="true" />}
        {t(some ? 'path.edit' : 'path.add')}
      </Button>
    </div>
  );
}

/** The tasks of one path, in order; the list is saved as a whole. */
function ChainTasksDrawer({ path, onClose, onSaved, onReload }: { path: ChainTasks; onClose: () => void; onSaved: (path: ChainTasks) => void; onReload: () => void }) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const chainName = useChainName();
  const client = useApiClient();
  const all = useApiLoad(() => companyTasksApi.list(client), [client]);
  const [tasks, setTasks] = useState<readonly CompanyTask[]>(path.tasks);
  const [choice, setChoice] = useState('');
  const [adding, setAdding] = useState(false);
  const [moved, setMoved] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const open = all.state.status === 'ready' ? all.state.data.items.filter((task) => !tasks.some((one) => one.id === task.id)) : [];
  const chosen = open.find((task) => task.id === choice);
  const full = tasks.length >= PATH_MAX;
  // A task that is chosen but not yet put into the list is saved with it: nobody presses two buttons for one task.
  const result = chosen && !full ? [...tasks, chosen] : tasks;
  const changed = result.map((task) => task.id).join() !== path.tasks.map((task) => task.id).join();

  function put(task: CompanyTask) {
    setTasks((now) => [...now, task]);
    setChoice('');
  }

  /** The task that was chosen goes into the list first, or the new one would take its place (q1172-2). */
  function startNew() {
    if (chosen) put(chosen);
    if (result.length < PATH_MAX) setAdding(true);
  }

  async function save(): Promise<boolean> {
    setFailure(null);
    setSaving(true);
    const ids = result.map((task) => task.id);
    const outcome = await callApi(() => companyTasksApi.setOfPath(client, path.chain_id, ids, path.version));
    setSaving(false);
    if (outcome.ok) onSaved(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <>
      <SideForm
        title={t('path.title')}
        description={t('path.text', { name: chainName(path.chain_name) })}
        submitLabel={t('save')}
        saving={saving}
        canSubmit={changed}
        onSubmit={save}
        onClose={onClose}
      >
        {failure && isGone(failure) ? (
          <InlineMessage tone="warning" role="alert">
            {t('path.gone')}{' '}
            <Button type="button" size="sm" variant="outline" onClick={onReload}>
              {t('reload')}
            </Button>
          </InlineMessage>
        ) : failure ? (
          <RuleFailure failure={failure} onReload={onReload} staleText={t('path.stale')} />
        ) : null}
        <div role="status" aria-live="polite" className="sr-only">
          {moved}
        </div>
        {tasks.length === 0 ? (
          <div className="flex items-center gap-3 rounded-card border border-border p-4">
            <CirclePlayIcon className="size-6 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div>
              <p className="text-sm font-medium">{t('path.none_title')}</p>
              <p className="text-sm text-muted-foreground">{t('path.none_text')}</p>
            </div>
          </div>
        ) : (
          <ol className="flex flex-col gap-2">
            {tasks.map((task, index) => {
              const name = words.name(task);
              const missing = words.missing(task.assignee);
              const move = (delta: -1 | 1) => {
                setTasks(moveItem([...tasks], index, delta));
                setMoved(t('path.moved', { name, n: index + 1 + delta }));
              };
              return (
                <li key={task.id} className="flex items-start gap-2 rounded-card border border-border p-3">
                  <span className="min-w-5 pt-1.5 text-sm text-muted-foreground tabular-nums">{index + 1}</span>
                  <div className="min-w-0 grow pt-1.5 text-sm">
                    <p className="font-medium wrap-anywhere">
                      {name}
                      {task.active ? null : <span className="text-xs font-normal text-muted-foreground"> ({`${t('off')}، ${t('off_note')}`})</span>}
                    </p>
                    <p className="text-muted-foreground">
                      {words.doer(task.assignee)} · {words.due(task.due_days)}
                    </p>
                    {missing ? <p className="text-xs text-warning-fg">{missing}</p> : null}
                  </div>
                  <div className="flex shrink-0">
                    {/* Vertical arrows: earlier / later, not mirrored in RTL. */}
                    <Button type="button" variant="ghost" size="icon" aria-label={t('path.up', { name })} disabled={index === 0} onClick={() => move(-1)}>
                      <ArrowUpIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" variant="ghost" size="icon" aria-label={t('path.down', { name })} disabled={index === tasks.length - 1} onClick={() => move(1)}>
                      <ArrowDownIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" variant="ghost" size="icon" aria-label={t('path.remove', { name })} onClick={() => setTasks(tasks.filter((one) => one.id !== task.id))}>
                      <XIcon aria-hidden="true" />
                    </Button>
                  </div>
                </li>
              );
            })}
          </ol>
        )}
        {full ? (
          <p className="text-sm text-muted-foreground">{t('path.full', { count: PATH_MAX })}</p>
        ) : (
          <div className="flex flex-col gap-3">
            {all.state.status === 'failed' ? (
              <InlineMessage tone="warning" role="alert">
                {t('path.list_failed')}{' '}
                <Button type="button" size="sm" variant="outline" onClick={all.reload}>
                  {t('path.retry')}
                </Button>
              </InlineMessage>
            ) : (
              <Field label={t('path.task')} hint={all.state.status === 'ready' && open.length === 0 && tasks.length > 0 ? t('path.all_added') : undefined}>
                {(control) => (
                  <Select {...control} name="path-task" value={choice} disabled={all.state.status === 'loading' || open.length === 0} onChange={(event) => setChoice(event.target.value)}>
                    <option value="">{t('path.pick')}</option>
                    {groupsOf(open).map((group) => (
                      <optgroup key={group.module} label={words.module(group.module)}>
                        {group.tasks.map((task) => (
                          <option key={task.id} value={task.id}>
                            {task.active ? words.name(task) : `${words.name(task)} (${t('off')})`}
                          </option>
                        ))}
                      </optgroup>
                    ))}
                  </Select>
                )}
              </Field>
            )}
            <div className="flex flex-wrap gap-2">
              <Button type="button" size="sm" variant="outline" disabled={!chosen} onClick={() => (chosen ? put(chosen) : undefined)}>
                <PlusIcon aria-hidden="true" />
                {t('path.add')}
              </Button>
              <Button type="button" size="sm" variant="ghost" onClick={startNew}>
                {t('path.new')}
              </Button>
            </div>
          </div>
        )}
        <p className="text-xs text-muted-foreground">{t('path.together')}</p>
      </SideForm>
      {adding ? (
        <TaskDrawer
          task={null}
          onClose={() => setAdding(false)}
          onReload={() => setAdding(false)}
          onSaved={(task) => {
            setAdding(false);
            put(task);
          }}
        />
      ) : null}
    </>
  );
}
