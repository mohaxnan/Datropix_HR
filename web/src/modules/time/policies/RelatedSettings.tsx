import { ListChecksIcon, WalletIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { attendanceItemHref } from '@/modules/payroll/paySettings/items/itemPaths';
import { useScheduleTranslation } from '../useScheduleTranslation';

/** The built-in request each kind of policy judges. */
const REQUEST_CODE = { OVERTIME: 'overtime_request', EXCUSE: 'short_absence' } as const;

/** «Related settings» under the list: who approves these requests, and how overtime is paid. Each only for who may open it. */
export function RelatedSettings({ kind }: { kind: keyof typeof REQUEST_CODE }) {
  const { t } = useScheduleTranslation();
  const { can } = usePermissions();
  const approvals = can(PERMISSION.approvalsTypeManage);
  const pay = kind === 'OVERTIME' && can(PERMISSION.payrollComponentManage);
  if (!approvals && !pay) return null;
  return (
    <section aria-labelledby="policies-related" className="mt-6">
      <h2 id="policies-related" className="mb-3 text-sm font-semibold">
        {t('policies.related.title')}
      </h2>
      <ul className="grid grid-cols-1 gap-3 sm:max-w-2xl sm:grid-cols-2">
        {approvals ? <ApprovalCard kind={kind} /> : null}
        {pay ? (
          <Card href={attendanceItemHref('OVERTIME', '')} icon={<WalletIcon aria-hidden="true" />} title={t('policies.related.pay')} text={t('policies.related.payText')} />
        ) : null}
      </ul>
    </section>
  );
}

function ApprovalCard({ kind }: { kind: keyof typeof REQUEST_CODE }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const type = state.status === 'ready' ? state.data.items.find((candidate) => candidate.code === REQUEST_CODE[kind]) : undefined;
  return (
    <Card
      // Until the type is known, and when it cannot be read: the list it stands in.
      href={type ? APPROVALS_PATHS.type(type.id, 'paths') : APPROVALS_PATHS.types}
      icon={<ListChecksIcon aria-hidden="true" />}
      title={t(`policies.related.approval.${kind}`)}
      text={t('policies.related.approvalText')}
    />
  );
}

function Card({ href, icon, title, text }: { href: string; icon: ReactNode; title: string; text: string }) {
  return (
    <li>
      <a
        href={href}
        className="flex h-full items-start gap-3 rounded-card border border-border bg-card px-4 py-3 text-sm outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring [&_svg]:mt-0.5 [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-muted-foreground"
      >
        {icon}
        <span className="flex flex-col gap-1">
          <span className="font-medium">{title}</span>
          <span className="text-muted-foreground">{text}</span>
        </span>
      </a>
    </li>
  );
}
