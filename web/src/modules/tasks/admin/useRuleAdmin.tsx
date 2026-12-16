import { type ReactNode, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { tasksApi } from '../tasksApi';
import { useTasksTranslation } from '../useTasksTranslation';
import { RuleDialog, type RuleForType } from './RuleDialog';
import { type TaskRule, inputOf } from './ruleModel';
import { useRuleLookups } from './useRuleLookups';

/** The rules, the add / edit dialog and the on / off switch: shared by the rules page and a request type. */
export function useRuleAdmin(forType?: RuleForType) {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const client = useApiClient();
  const typeCode = forType?.code;
  const load = useApiLoad(() => tasksApi.rules(client, typeCode), [client, typeCode]);
  const lookups = useRuleLookups();
  const [dialog, setDialog] = useState<{ rule: TaskRule | null } | null>(null);
  const [savingId, setSavingId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const data = load.state.status === 'ready' ? load.state.data : null;

  function put(saved: TaskRule) {
    if (!data) return;
    const known = data.items.some((rule) => rule.id === saved.id);
    load.setData({ ...data, items: known ? data.items.map((rule) => (rule.id === saved.id ? saved : rule)) : [...data.items, saved] });
  }

  /** An edit can take a rule away from this request type: the server says which still act on it. */
  async function recheck() {
    const outcome = await callApi(() => tasksApi.rules(client, typeCode));
    if (outcome.ok) load.setData(outcome.data);
  }

  async function toggle(rule: TaskRule) {
    setNotice(null);
    setFailure(null);
    setSavingId(rule.id);
    const outcome = await callApi(() => tasksApi.updateRule(client, rule.id, inputOf(rule, !rule.enabled)));
    setSavingId(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    put(outcome.data);
    setNotice(t(outcome.data.enabled ? 'rule.turned_on' : 'rule.turned_off', { name: pick(rule.name_ar, rule.name_en) }));
  }

  function open(rule: TaskRule | null) {
    setNotice(null);
    setFailure(null);
    setDialog({ rule });
  }

  const dialogNode: ReactNode =
    dialog && data ? (
      <RuleDialog
        rule={dialog.rule}
        events={data.events}
        lookups={lookups}
        forType={forType}
        onClose={() => setDialog(null)}
        onReload={() => {
          setDialog(null);
          load.reload();
        }}
        onSaved={(saved) => {
          setDialog(null);
          put(saved);
          setNotice(t('rule.saved'));
          if (typeCode) void recheck();
        }}
      />
    ) : null;

  return { state: load.state, reload: load.reload, lookups, savingId, notice, failure, open, toggle, dialogNode };
}
