import {
  ArchiveIcon,
  BadgeCheckIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  ClockIcon,
  PackageCheckIcon,
  type LucideIcon,
  UndoIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { Badge, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import type { AssetStatus, Assignment } from './custodyTypes';
import { useCustodyTranslation } from './useCustodyTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/** An amount in SAR from halalas (left-to-right inside Arabic); `unit` adds "ر.س" / "SAR". */
export function Money({ halalas, unit = false }: { halalas: number; unit?: boolean }) {
  const { t } = useCustodyTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas)}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const ASSET_LOOK: Record<AssetStatus, { tone: Tone; icon: LucideIcon }> = {
  AVAILABLE: { tone: 'success', icon: CircleCheckIcon },
  ASSIGNED: { tone: 'info', icon: PackageCheckIcon },
  RETIRED: { tone: 'muted', icon: ArchiveIcon },
};

/** Asset status = icon shape + text (never colour alone). */
export function AssetStatusBadge({ status }: { status: AssetStatus }) {
  const { t } = useCustodyTranslation();
  const look = ASSET_LOOK[status] ?? ASSET_LOOK.AVAILABLE;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`assetStatus.${status}`)}
    </Badge>
  );
}

/** Open / returned, and whether the receipt is acknowledged. */
export function AssignmentBadges({ assignment }: { assignment: Assignment }) {
  const { t } = useCustodyTranslation();
  if (assignment.status === 'RETURNED') {
    return assignment.condition_in === 'LOST' ? (
      <Badge tone="danger" icon={CircleAlertIcon}>
        {t('assignment.lost')}
      </Badge>
    ) : (
      <Badge tone="muted" icon={UndoIcon}>
        {t('assignment.RETURNED')}
      </Badge>
    );
  }
  return (
    <span className="flex flex-wrap gap-1.5">
      <Badge tone="info" icon={PackageCheckIcon}>
        {t('assignment.OPEN')}
      </Badge>
      {assignment.acknowledged ? (
        <Badge tone="success" icon={BadgeCheckIcon}>
          {assignment.acknowledged_via === 'SIGNED_FORM' ? t('assignment.signedForm') : t('assignment.acknowledged')}
        </Badge>
      ) : (
        <Badge tone="warning" icon={ClockIcon}>
          {t('assignment.notAcknowledged')}
        </Badge>
      )}
    </span>
  );
}

/**
 * One employee's custody (or the signed-in employee's): asset, handed over (date + condition),
 * returned (date + condition), status. `actions` renders the row's buttons (return, acknowledge…).
 */
export function AssignmentsTable({
  assignments,
  caption,
  actions,
}: {
  assignments: readonly Assignment[];
  caption: string;
  actions?: (assignment: Assignment) => ReactNode;
}) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('col.asset')}</th>
            <th scope="col" className={thClasses}>{t('col.handedOver')}</th>
            <th scope="col" className={thClasses}>{t('col.returned')}</th>
            <th scope="col" className={moneyClasses}>{t('col.value')}</th>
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
              <th scope="row" className={thClasses}>
                {assignment.asset_name}
                <span className="block text-xs text-muted-foreground">
                  {t(`category.${assignment.category}`)} · <Ltr>{assignment.asset_code}</Ltr>
                  {assignment.serial_number ? (
                    <>
                      {' · '}
                      <Ltr>{assignment.serial_number}</Ltr>
                    </>
                  ) : null}
                </span>
              </th>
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
                ) : (
                  <span className="text-muted-foreground">{t('assignment.stillWithEmployee')}</span>
                )}
              </td>
              <td className={moneyClasses}>{assignment.value === null ? '—' : <Money halalas={assignment.value} />}</td>
              <td className={tdClasses}>
                <AssignmentBadges assignment={assignment} />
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

/** A small row button with an icon. */
export function RowButton({ icon: Icon, label, onClick, disabled }: { icon: LucideIcon; label: string; onClick: () => void; disabled?: boolean }) {
  return (
    <Button type="button" size="sm" variant="outline" onClick={onClick} disabled={disabled}>
      <Icon aria-hidden="true" />
      {label}
    </Button>
  );
}
