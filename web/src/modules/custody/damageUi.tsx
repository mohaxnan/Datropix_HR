import { BadgeCheckIcon, CircleAlertIcon, CircleMinusIcon, ClockIcon, GaugeIcon, HandCoinsIcon, type LucideIcon, MailIcon, MessageSquareWarningIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge } from '@/modules/approvals/approvalsUi';
import { OpenCaseDialog } from './DamageDialogs';
import { CUSTODY_MAX_PAGE, custodyApi } from './custodyApi';
import type { Assignment, DamageCase } from './custodyTypes';
import { Money } from './custodyUi';
import { type DamageStage, damageStageOf, needsDamageCase } from './damageModel';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const STAGE_LOOK: Record<DamageStage, { tone: Tone; icon: LucideIcon }> = {
  UNDECIDED: { tone: 'info', icon: GaugeIcon },
  NOT_TOLD: { tone: 'warning', icon: MailIcon },
  CAN_OBJECT: { tone: 'warning', icon: ClockIcon },
  OBJECTED: { tone: 'warning', icon: MessageSquareWarningIcon },
  DUE: { tone: 'warning', icon: HandCoinsIcon },
  NOT_CHARGED: { tone: 'muted', icon: CircleMinusIcon },
  RECOVERED: { tone: 'success', icon: BadgeCheckIcon },
  WAIVED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Where a case stands; `own` = the words for the employee himself. */
export function DamageBadge({ item, own = false }: { item: DamageCase; own?: boolean }) {
  const { t } = useCustodyTranslation();
  const stage = damageStageOf(item);
  const look = STAGE_LOOK[stage];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`damage.stage.${own ? 'own' : 'hr'}.${stage}`)}
    </Badge>
  );
}

const linkClasses = 'inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0';

/** To the case of an item, for the employee himself and for who may decide it. */
export function CaseLink({ id, of }: { id: string; of: string }) {
  const { t } = useCustodyTranslation();
  return (
    <Link href={CUSTODY_PATHS.damageCase(id)} className={linkClasses}>
      {t('damage.open')} <span className="sr-only">{of}</span>
    </Link>
  );
}

/**
 * Opening a case, wherever a return is recorded or shown. A return alone asks the employee for nothing, so after one
 * that came back damaged, lost or incomplete the next step is offered in words; it can also be taken later.
 */
export function useOpenCase(/** Null while it is not known yet. */ isMe: (employeeId: string) => boolean | null) {
  const { t } = useCustodyTranslation();
  const { can } = usePermissions();
  const [offered, setOffered] = useState<Assignment | null>(null);
  const [opening, setOpening] = useState<Assignment | null>(null);
  const may = (item: Assignment) => can(PERMISSION.custodyDamageManage) && isMe(item.employee_id) === false && needsDamageCase(item);
  return {
    may,
    open: setOpening,
    /** After a return: null or one that needs no case takes the offer away. */
    offer: (item: Assignment | null) => setOffered(item && may(item) ? item : null),
    offerNote: offered ? (
      <InlineMessage tone="info" className="mb-4">
        <p>{t('damage.offer', { name: offered.asset_name })}</p>
        <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => setOpening(offered)}>
          <CircleAlertIcon aria-hidden="true" />
          {t('damage.create.open')} <span className="sr-only">{offered.asset_name}</span>
        </Button>
      </InlineMessage>
    ) : null,
    dialog: opening ? <OpenCaseDialog assignment={opening} onClose={() => setOpening(null)} onSaved={(created) => navigate(CUSTODY_PATHS.damageCase(created.id))} /> : null,
  };
}

/**
 * At the end of service: cases of returned items that are still open. The settlement takes nothing of them by itself,
 * and the clearance paper waits for them. Only for who may read the cases.
 */
export function DamageAtExit({ employeeId }: { employeeId: string }) {
  const { can } = usePermissions();
  return can(PERMISSION.custodyDamageManage) ? <OpenCasesAtExit employeeId={employeeId} /> : null;
}

function OpenCasesAtExit({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => custodyApi.listDamageCases(client, { employee_id: employeeId, limit: CUSTODY_MAX_PAGE }), [client, employeeId]);
  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    return state.failure.kind === 'denied' ? null : (
      <InlineMessage tone="warning">
        {t('damage.exit.failed')}{' '}
        <button type="button" className="underline underline-offset-4" onClick={reload}>
          {t('clearance.retry')}
        </button>
      </InlineMessage>
    );
  }
  const open = state.data.items.filter((item) => item.status === 'OPEN' || item.status === 'CHARGED');
  if (open.length === 0) return null;
  return (
    <InlineMessage tone="warning">
      <p className="font-semibold">{t('damage.exit.title')}</p>
      <p>{t('damage.exit.hint')}</p>
      <ul className="mt-2 flex flex-col gap-1">
        {open.map((item) => (
          <li key={item.id} className="flex flex-wrap items-center gap-x-3">
            <span className="wrap-anywhere">{item.asset_name}</span>
            <span>{t(`damage.stage.hr.${damageStageOf(item)}`)}</span>
            {item.status === 'OPEN' ? null : (
              <span>
                {t('damage.money.remaining')}: <Money halalas={item.remaining} unit />
              </span>
            )}
            <CaseLink id={item.id} of={item.asset_name} />
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}
