import {
  ArchiveIcon,
  CalendarClockIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  ClockIcon,
  DownloadIcon,
  MessageSquareWarningIcon,
  PackageCheckIcon,
  SearchXIcon,
  type LucideIcon,
  UndoIcon,
  WrenchIcon,
} from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Riyal } from '@/components/common/Riyal';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useNarrow } from '@/modules/approvals/designer/designerUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { CUSTODY_PATHS } from './paths';
import { custodyApi } from './custodyApi';
import { isOpenStage, refusalOf, stageOf } from './custodyModel';
import type { AssetCategory, AssetState, Assignment, CustodyRequest, CustodyRequestStatus, CustodyStage, CustodyTypeRef } from './custodyTypes';
import { useCustodyTranslation } from './useCustodyTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/** An amount in SAR from halalas (left-to-right inside Arabic); `unit` adds "ر.س" / "SAR". */
export function Money({ halalas, unit = false }: { halalas: number; unit?: boolean }) {
  const { t } = useCustodyTranslation();
  const amount = formatSar(halalas);
  if (unit) return <Riyal amount={amount} unit={t('common.sar')} />;
  return (
    <bdi dir="ltr" className="whitespace-nowrap tabular-nums">
      {amount}
    </bdi>
  );
}

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const ASSET_LOOK: Record<AssetState, { tone: Tone; icon: LucideIcon }> = {
  AVAILABLE: { tone: 'success', icon: CircleCheckIcon },
  ASSIGNED: { tone: 'info', icon: PackageCheckIcon },
  MAINTENANCE: { tone: 'warning', icon: WrenchIcon },
  LOST: { tone: 'danger', icon: SearchXIcon },
  RETIRED: { tone: 'muted', icon: ArchiveIcon },
};

/** Where an asset is = icon shape + text (never colour alone). */
export function AssetStateBadge({ state }: { state: AssetState }) {
  const { t } = useCustodyTranslation();
  const look = ASSET_LOOK[state] ?? ASSET_LOOK.AVAILABLE;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`assetState.${state}`)}
    </Badge>
  );
}

const STAGE_LOOK: Record<CustodyStage, { tone: Tone; icon: LucideIcon }> = {
  AWAITING_RECEIPT: { tone: 'warning', icon: ClockIcon },
  DISPUTED: { tone: 'danger', icon: MessageSquareWarningIcon },
  HELD: { tone: 'info', icon: PackageCheckIcon },
  RETURN_DUE: { tone: 'warning', icon: CalendarClockIcon },
  RETURNED: { tone: 'muted', icon: UndoIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  SETTLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Where an assignment stands; a late or lost one says so. */
export function StageBadge({ assignment, own = false }: { assignment: Assignment; /** On his own page: "with you". */ own?: boolean }) {
  const { t } = useCustodyTranslation();
  const stage = stageOf(assignment);
  if (stage === 'RETURNED' && assignment.condition_in === 'LOST') {
    return (
      <Badge tone="danger" icon={CircleAlertIcon}>
        {t('stage.lost')}
      </Badge>
    );
  }
  if (assignment.overdue && (stage === 'RETURN_DUE' || stage === 'HELD')) {
    return (
      <Badge tone="danger" icon={CircleAlertIcon}>
        {t('stage.overdue')}
      </Badge>
    );
  }
  const look = STAGE_LOOK[stage] ?? STAGE_LOOK.HELD;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(own && stage === 'HELD' ? 'stage.HELD_own' : `stage.${stage}`)}
    </Badge>
  );
}

const REQUEST_LOOK: Record<CustodyRequestStatus, { tone: Tone; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'warning', icon: PackageCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleAlertIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  COMPLETED: { tone: 'success', icon: CircleCheckIcon },
};

/** APPROVED waits for somebody to hand over (ISSUE) or collect (RETURN): the words say which. */
export function RequestBadge({ status, kind }: { status: CustodyRequestStatus; kind: 'ISSUE' | 'RETURN' }) {
  const { t } = useCustodyTranslation();
  const look = REQUEST_LOOK[status] ?? REQUEST_LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(status === 'APPROVED' ? `requestStatus.APPROVED_${kind}` : `requestStatus.${status}`)}
    </Badge>
  );
}

/** Why HR closed an approved request, as the employee reads it too. */
export function CloseReason({ request }: { request: CustodyRequest }) {
  const { t } = useCustodyTranslation();
  if (!request.close_reason) return null;
  return (
    <p className="mt-1 text-sm whitespace-pre-line wrap-anywhere">
      <span className="text-muted-foreground">{t('request.closedBecause')}:</span> {request.close_reason}
    </p>
  );
}

/** The company's name of a type; the built-in name of the category for an item without one. */
export function useTypeName() {
  const { t } = useCustodyTranslation();
  const pick = usePick();
  return (type: Pick<CustodyTypeRef, 'name_ar' | 'name_en'> | null | undefined, category?: AssetCategory): string =>
    (type ? pick(type.name_ar, type.name_en) : '') || (category ? t(`category.${category}`) : t('common.unknownType'));
}

/** "Laptop · IT-0001 · SN-1": the type, the company's number and the item's own. */
export function ItemDetails({ item }: { item: Pick<Assignment, 'custody_type' | 'category' | 'asset_code' | 'serial_number'> }) {
  const typeName = useTypeName();
  return (
    <>
      {typeName(item.custody_type, item.category)} · <Ltr>{item.asset_code}</Ltr>
      {item.serial_number ? (
        <>
          {' · '}
          <Ltr>{item.serial_number}</Ltr>
        </>
      ) : null}
    </>
  );
}

/** What the employee objects to, in his words. */
export function DisputeNote({ assignment, own = false }: { assignment: Assignment; /** He reads his own words. */ own?: boolean }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  const dispute = assignment.dispute;
  if (!dispute || dispute.resolved_at) return null;
  return (
    <InlineMessage tone="warning">
      <p className="font-semibold">
        {t(own ? 'dispute.saidOwn' : 'dispute.said')}: {t(`dispute.reason.${dispute.reason}`)}
      </p>
      {dispute.note ? <p className="wrap-anywhere whitespace-pre-line">{dispute.note}</p> : null}
      <p className="text-xs">{dates.instant(dispute.disputed_at)}</p>
    </InlineMessage>
  );
}

type Paper = { kind: 'HANDOVER' | 'RETURN'; assignment: Pick<Assignment, 'id' | 'asset_code' | 'asset_name'> } | { kind: 'CLEARANCE'; employeeId: string };

/** Downloads one of the three papers (hand-over receipt, return receipt, clearance) in the language of the screen. */
export function PaperButton({ paper }: { paper: Paper }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const language = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function download() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi<unknown>(() =>
      paper.kind === 'CLEARANCE'
        ? custodyApi.clearancePdf(client, paper.employeeId, language)
        : custodyApi.receiptPdf(client, paper.assignment.id, paper.kind, language),
    );
    setBusy(false);
    if (!outcome.ok) return setFailure(outcome.failure);
    const name = paper.kind === 'CLEARANCE' ? 'custody-clearance' : `custody-${paper.kind.toLowerCase()}-${paper.assignment.asset_code.replace(/[^\w-]+/g, '_')}`;
    saveBlob(`${name}.pdf`, new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
  }
  const refused = failure ? refusalOf(failure.details) : null;
  return (
    <div className="flex flex-col items-start gap-2">
      <Button type="button" size="sm" variant="outline" className="max-sm:h-11" disabled={busy} onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {busy ? t('paper.busy') : t(`paper.${paper.kind}`)}{' '}
        {paper.kind === 'CLEARANCE' ? null : <span className="sr-only">{paper.assignment.asset_name}</span>}
      </Button>
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`refused.${refused}`)}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
    </div>
  );
}

/** The papers an assignment has: no hand-over receipt while it is disputed, no return receipt of a lost item. */
export function AssignmentPapers({ assignment }: { assignment: Assignment }) {
  const stage = stageOf(assignment);
  return (
    <>
      {stage !== 'DISPUTED' && stage !== 'CANCELLED' ? <PaperButton paper={{ kind: 'HANDOVER', assignment }} /> : null}
      {stage === 'RETURNED' && assignment.condition_in !== 'LOST' ? <PaperButton paper={{ kind: 'RETURN', assignment }} /> : null}
    </>
  );
}

/**
 * One employee's custody as HR sees it: asset with its accessories, handed over, returned, where it
 * stands. `actions` renders the row's buttons.
 */
export function AssignmentsTable({
  assignments,
  caption,
  holder,
  hideAsset = false,
  actions,
}: {
  assignments: readonly Assignment[];
  caption: string;
  /** Several employees in one list: the name of each. */
  holder?: (assignment: Assignment) => string;
  /** The list is about one item: its name stands above it. */
  hideAsset?: boolean;
  actions?: (assignment: Assignment) => ReactNode;
}) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  const narrow = useNarrow();
  if (narrow) {
    return (
      <ul aria-label={caption} className="flex flex-col gap-3">
        {assignments.map((assignment) => (
          <AssignmentCard key={assignment.id} item={assignment} holder={holder?.(assignment)} hideAsset={hideAsset}>
            <DisputeNote assignment={assignment} />
            {actions?.(assignment)}
          </AssignmentCard>
        ))}
      </ul>
    );
  }
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {holder ? <th scope="col" className={thClasses}>{t('field.employee')}</th> : null}
            {hideAsset ? null : <th scope="col" className={thClasses}>{t('col.asset')}</th>}
            <th scope="col" className={thClasses}>{t('col.handedOver')}</th>
            <th scope="col" className={thClasses}>{t('col.returned')}</th>
            {hideAsset ? null : <th scope="col" className={moneyClasses}>{t('col.value')}</th>}
            <th scope="col" className={thClasses}>{t('col.status')}</th>
            {actions ? (
              <th scope="col" className={thClasses}>
                <span className="sr-only">{t('col.actions')}</span>
              </th>
            ) : null}
          </tr>
        </thead>
        <tbody>
          {assignments.map((assignment) => (
            <tr key={assignment.id} className="border-t border-border">
              {holder ? (
                <th scope="row" className={thClasses}>
                  <HolderLink assignment={assignment} name={holder(assignment)} />
                  {hideAsset ? <AccessoriesText assignment={assignment} /> : null}
                </th>
              ) : null}
              {hideAsset ? null : (
                <th scope={holder ? undefined : 'row'} className={thClasses}>
                  <AssetLink assignment={assignment} />
                  <span className="block text-xs text-muted-foreground">
                    <ItemDetails item={assignment} />
                  </span>
                  <AccessoriesText assignment={assignment} />
                </th>
              )}
              <td className={tdClasses}>
                {dates.civil(assignment.assigned_on)}
                <span className="block text-xs text-muted-foreground">{t(`condition.${assignment.condition_out}`)}</span>
              </td>
              <td className={tdClasses}>
                {assignment.returned_on ? (
                  <>
                    {dates.civil(assignment.returned_on)}
                    {assignment.condition_in ? (
                      <span className="block text-xs text-muted-foreground">{t(`condition.${assignment.condition_in}`)}</span>
                    ) : null}
                  </>
                ) : assignment.settled_on ? (
                  <>
                    {dates.civil(assignment.settled_on)}
                    {assignment.settled_as ? <span className="block text-xs text-muted-foreground">{t(`settled.${assignment.settled_as}`)}</span> : null}
                  </>
                ) : (
                  <span className="text-muted-foreground">{assignment.status === 'CANCELLED' || assignment.status === 'SETTLED' ? '—' : t('assignment.stillWithEmployee')}</span>
                )}
              </td>
              {hideAsset ? null : <td className={moneyClasses}>{assignment.value === null ? '—' : <Money halalas={assignment.value} />}</td>}
              <td className={tdClasses}>
                <div className="flex max-w-72 flex-col items-start gap-1">
                  <StageBadge assignment={assignment} />
                  {assignment.acknowledged && isOpenStage(stageOf(assignment)) ? (
                    <span className="text-xs text-muted-foreground">{t(assignment.acknowledged_via === 'SIGNED_FORM' ? 'assignment.signedForm' : 'assignment.acknowledged')}</span>
                  ) : null}
                  {assignment.expected_return_on && isOpenStage(stageOf(assignment)) ? (
                    <span className="text-xs text-muted-foreground">{t('assignment.expected', { date: dates.civil(assignment.expected_return_on) })}</span>
                  ) : null}
                  <DamageText assignment={assignment} />
                  <DisputeNote assignment={assignment} />
                </div>
              </td>
              {actions ? (
                <td className={tdClasses}>
                  <div className="flex flex-wrap gap-2">{actions(assignment)}</div>
                </td>
              ) : null}
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

function HolderLink({ assignment, name }: { assignment: Assignment; name: string }) {
  return (
    <Link href={`${PEOPLE_PATHS.employee(assignment.employee_id)}?tab=custody`} className="font-medium text-primary underline-offset-4 hover:underline">
      {name}
    </Link>
  );
}

/** To the page of the item, for who may read the catalogue. */
function AssetLink({ assignment }: { assignment: Assignment }) {
  const { can } = usePermissions();
  if (!can(PERMISSION.custodyAssetRead)) return <>{assignment.asset_name}</>;
  return (
    <Link href={CUSTODY_PATHS.asset(assignment.asset_id)} className="text-primary underline-offset-4 hover:underline">
      {assignment.asset_name}
    </Link>
  );
}

/** The custody pages of HR, each for who may open it. */
export function CustodyTabs({ current }: { current: string }) {
  const { t } = useCustodyTranslation();
  const { can } = usePermissions();
  const pages = [
    { href: CUSTODY_PATHS.assets, label: t('pages.assets'), show: can(PERMISSION.custodyAssetRead) },
    { href: CUSTODY_PATHS.assignments, label: t('pages.assignments'), show: can(PERMISSION.custodyAssignmentManage) },
    { href: CUSTODY_PATHS.requests, label: t('pages.requests'), show: can(PERMISSION.custodyAssignmentManage) },
    { href: CUSTODY_PATHS.damageCases, label: t('pages.damage'), show: can(PERMISSION.custodyDamageManage) },
    { href: CUSTODY_PATHS.types, label: t('pages.types'), show: can(PERMISSION.custodyAssetManage) },
  ].filter((page) => page.show);
  if (pages.length < 2) return null;
  return (
    <nav aria-label={t('pages.label')} className="mb-6 flex flex-wrap gap-x-6 gap-y-1 border-b border-border text-sm">
      {pages.map(({ href, label }) => (
        <Link
          key={href}
          href={href}
          aria-current={href === current ? 'page' : undefined}
          className={cn(
            'inline-flex min-h-11 items-center border-b-2 outline-none focus-visible:ring-2 focus-visible:ring-ring',
            href === current ? 'border-primary font-semibold' : 'border-transparent text-muted-foreground hover:text-foreground',
          )}
        >
          {label}
        </Link>
      ))}
    </nav>
  );
}

/** One item; its buttons stand under it, so a phone needs no sideways scrolling. */
export function AssignmentCard({
  item,
  own = false,
  highlight = false,
  holder,
  hideAsset = false,
  children,
}: {
  item: Assignment;
  own?: boolean;
  highlight?: boolean;
  holder?: string;
  hideAsset?: boolean;
  children?: ReactNode;
}) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  return (
    <li className={cn('flex min-w-0 flex-col gap-3 rounded-card border bg-card p-4', highlight ? 'border-warning-border' : 'border-border')}>
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-semibold wrap-anywhere">{hideAsset ? holder : own ? item.asset_name : <AssetLink assignment={item} />}</h3>
          {hideAsset ? null : (
            <p className="text-sm text-muted-foreground">
              <ItemDetails item={item} />
            </p>
          )}
          {holder && !hideAsset ? (
            <p className="text-sm">
              <HolderLink assignment={item} name={holder} />
            </p>
          ) : null}
        </div>
        <StageBadge assignment={item} own={own} />
      </div>
      <div className="text-sm">
        <p>{t('mine.handedOver', { date: dates.civil(item.assigned_on), condition: t(`condition.${item.condition_out}`) })}</p>
        {item.returned_on && item.condition_in ? (
          <p>{t('mine.returned', { date: dates.civil(item.returned_on), condition: t(`condition.${item.condition_in}`) })}</p>
        ) : null}
        {item.settled_on && item.settled_as ? <p>{t('settled.on', { date: dates.civil(item.settled_on), how: t(`settled.${item.settled_as}`) })}</p> : null}
        <DamageText assignment={item} own={own} />
        {item.expected_return_on && isOpenStage(stageOf(item)) ? (
          <p className={item.overdue ? 'font-medium text-danger-fg' : undefined}>{t('assignment.expected', { date: dates.civil(item.expected_return_on) })}</p>
        ) : null}
        <AccessoriesText assignment={item} />
      </div>
      <div className="flex flex-wrap items-start gap-2 empty:hidden">{children}</div>
    </li>
  );
}

/** That a case about damage or loss exists, and where it stands; its details are on its own page. */
function DamageText({ assignment, own = false }: { assignment: Assignment; own?: boolean }) {
  const { t } = useCustodyTranslation();
  if (!assignment.damage_case) return null;
  return (
    <span className="block text-xs text-muted-foreground">
      {t('damage.ref')}: {t(`damage.status.${own ? 'own' : 'hr'}.${assignment.damage_case.status}`)}
    </span>
  );
}

/** What went with the item, and what did not come back. */
export function AccessoriesText({ assignment }: { assignment: Pick<Assignment, 'accessories' | 'accessories_missing'> }) {
  const { t } = useCustodyTranslation();
  const { accessories = [], accessories_missing: missing = [] } = assignment;
  if (accessories.length === 0) return null;
  return (
    <span className="block text-xs font-normal text-muted-foreground wrap-anywhere">
      {t('field.accessories')}: {accessories.join(t('common.comma'))}
      {missing.length > 0 ? (
        <span className="block text-danger-fg">
          {t('assignment.missing')}: {missing.join(t('common.comma'))}
        </span>
      ) : null}
    </span>
  );
}

/** A small row button with an icon. */
export function RowButton({ icon: Icon, label, of, onClick, disabled }: { icon: LucideIcon; label: string; /** Names the row for a screen reader. */ of?: string; onClick: () => void; disabled?: boolean }) {
  return (
    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={onClick} disabled={disabled}>
      <Icon aria-hidden="true" />
      {label}
      {of ? (
        <>
          {' '}
          <span className="sr-only">{of}</span>
        </>
      ) : null}
    </Button>
  );
}
