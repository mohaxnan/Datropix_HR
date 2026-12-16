import { PlusIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import type { RequestType } from '@/modules/approvals/approvalsTypes';
import { useTasksTranslation } from '../useTasksTranslation';
import { RuleFailure } from './RuleDialog';
import { RuleList } from './RuleList';
import { RULES_PATH, rulesForType } from './ruleModel';
import { useRuleAdmin } from './useRuleAdmin';

/** In a request type: which tasks open when one of its requests is approved, with add, edit and on / off. */
export function TypeRules({ type }: { type: RequestType }) {
  const { t } = useTasksTranslation();
  const { can } = usePermissions();
  return (
    <section aria-labelledby="type-rules" className="flex flex-col gap-3 rounded-card border border-border p-4">
      <div>
        <h2 id="type-rules" className="text-base font-semibold">
          {t('rule.type.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('rule.type.text')}</p>
      </div>
      {can(PERMISSION.taskRuleManage) ? <Rules type={type} /> : <InlineMessage>{t('rule.denied')}</InlineMessage>}
    </section>
  );
}

function Rules({ type }: { type: RequestType }) {
  const { t } = useTasksTranslation();
  const admin = useRuleAdmin({ code: type.code, name_ar: type.name_ar, name_en: type.name_en });
  const { state } = admin;
  if (state.status === 'loading') return <LoadingState lines={3} label={t('rule.loading')} />;
  if (state.status === 'failed') {
    return state.failure.kind === 'denied' ? (
      <InlineMessage>{t('rule.denied')}</InlineMessage>
    ) : (
      <ApiFailureState failure={state.failure} onRetry={admin.reload} headingLevel={3} />
    );
  }
  const rules = rulesForType(state.data.items, type);
  return (
    <>
      <Notice text={admin.notice} />
      {admin.failure ? <RuleFailure failure={admin.failure} onReload={admin.reload} /> : null}
      {rules.length === 0 ? (
        <p className="text-sm">{t('rule.type.none')}</p>
      ) : (
        <RuleList
          rules={rules}
          events={state.data.events}
          lookups={admin.lookups}
          headingLevel={3}
          savingId={admin.savingId}
          typeCode={type.code}
          onEdit={admin.open}
          onToggle={(rule) => void admin.toggle(rule)}
        />
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button type="button" onClick={() => admin.open(null)}>
          <PlusIcon aria-hidden="true" />
          {t('rule.type.add')}
        </Button>
        <Link href={RULES_PATH} className="text-sm text-primary underline-offset-4 hover:underline">
          {t('rule.type.all')}
        </Link>
      </div>
      <p className="text-xs text-muted-foreground">{t('rule.type.at_once')}</p>
      {admin.dialogNode}
    </>
  );
}
