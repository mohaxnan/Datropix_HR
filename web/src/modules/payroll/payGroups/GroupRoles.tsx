import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { useChainName, useRoleNamesFor, useStepActorLabel } from '@/modules/approvals/approvalsUi';
import { chainOrder } from '@/modules/approvals/approvalsForms';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { SettingsCard } from '../paySettings/SettingsHead';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** The request type a run is approved by. */
const RUN_TYPE = 'payroll_run';

/** The third part: who approves the run. One path serves all groups, so it is shown here and changed on its own page. */
export function GroupRoles() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const type = state.data.items.find(({ code }) => code === RUN_TYPE);
  return (
    <SettingsCard id="pay-group-approval" title={t('paySettings.roles.title')}>
      {type ? <Path typeId={type.id} /> : <InlineMessage tone="warning">{t('paySettings.roles.missing')}</InlineMessage>}
    </SettingsCard>
  );
}

function Path({ typeId }: { typeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const chainName = useChainName();
  const { state, reload } = useApiLoad(() => approvalsApi.listChains(client, typeId), [client, typeId]);
  const chains = state.status === 'ready' ? chainOrder(state.data.items.filter(({ active }) => active)) : [];
  const roles = useRoleNamesFor(chains.flatMap(({ steps }) => steps.map((step) => step.role_code)));
  const actor = useStepActorLabel(roles);
  return (
    <>
      {/* Several paths in use: the conditions of each choose, and those are read on the page of the paths (q976-6). */}
      {chains.length > 0 ? <p className="-mt-3 text-sm text-muted-foreground">{t(chains.length > 1 ? 'paySettings.roles.aboutSeveral' : 'paySettings.roles.about')}</p> : null}
      {state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : chains.length === 0 ? (
        <InlineMessage tone="warning">{t('paySettings.roles.none')}</InlineMessage>
      ) : (
        chains.map((chain) => (
          <div key={chain.id}>
            {chains.length > 1 ? <h3 className="mb-1.5 text-sm font-semibold">{chainName(chain.name)}</h3> : null}
            <ol className="flex flex-col gap-2 text-sm">
              {chain.steps.map((step, index) => (
                <li key={index} className="flex items-center gap-3 rounded-input bg-muted px-3.5 py-2">
                  <span className="inline-flex size-6.5 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-control tabular-nums" aria-hidden="true">
                    {index + 1}
                  </span>
                  {actor(step)}
                </li>
              ))}
            </ol>
          </div>
        ))
      )}
      <p className="text-sm">
        <Link href={APPROVALS_PATHS.type(typeId, 'paths')} className="underline underline-offset-4 hover:no-underline">
          {t('paySettings.roles.link')}
        </Link>
      </p>
    </>
  );
}
