import type { TFunction } from 'i18next';
import { CheckIcon, CopyIcon, ShieldIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { type AuditEvent, changeRows, fieldLabelKey, i18nKeyOf } from './auditModel';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

type Translate = TFunction<'admin'>;

/** Known actions get words; a new action shows its code (never hidden, never an error). */
export function actionLabel(t: Translate, action: string): string {
  return t(`audit.action.${i18nKeyOf(action)}`, { defaultValue: action });
}

export function actorLabel(
  t: Translate,
  event: Pick<AuditEvent, 'actor_kind' | 'actor_user_id'> & Partial<Pick<AuditEvent, 'actor_employee'>>,
  pick?: (ar: string, en: string) => string,
) {
  if (event.actor_kind !== 'USER') return t(`audit.actor.${event.actor_kind}`);
  // T-0140: the actor's employee record (name + number) when the server sends it; else the user's ID, shortened.
  const employee = event.actor_employee;
  if (employee && pick) {
    return (
      <span>
        {pick(employee.full_name_ar, employee.full_name_en)} · <bdi dir="ltr">{employee.employee_code}</bdi>
      </span>
    );
  }
  return (
    <span>
      {t('audit.actor.USER')}{' '}
      {event.actor_user_id ? (
        <bdi dir="ltr" className="font-mono text-xs" title={event.actor_user_id}>
          {event.actor_user_id.slice(0, 8)}
        </bdi>
      ) : null}
    </span>
  );
}

export function recordLabel(t: Translate, event: Pick<AuditEvent, 'entity_type'>): string {
  return t(`audit.entity.${event.entity_type}`, { defaultValue: event.entity_type });
}

/** Before/after values: credential markers become words; everything else is shown as data, LTR-isolated. */
function ValueText({ value, present }: { value: unknown; present: boolean }) {
  const { t } = useAdminTranslation();
  if (!present || value === null || value === undefined || value === '') {
    return <span className="text-muted-foreground">{t('audit.value.empty')}</span>;
  }
  if (value === '[REDACTED]') return <span className="italic">{t('audit.value.redacted')}</span>;
  if (value === '[CHANGED]') return <span className="italic">{t('audit.value.changed')}</span>;
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  // overflow-wrap: break-word wraps at spaces and keeps a token whole in the column's min width (the
  // table scrolls sideways if needed); `break-all` split values mid-token at 375 px (QA #187 F6).
  return <bdi className="wrap-break-word">{text}</bdi>;
}

/** Detail of one audit event (ux/02 §5): action, time, actor, record, IP, reference, before/after. */
export function AuditEventDialog({ event, onClose }: { event: AuditEvent | null; onClose: () => void }) {
  const { t } = useAdminTranslation();
  const formatters = useDateFormatters();
  return (
    <Dialog open={event !== null} onOpenChange={(open) => (!open ? onClose() : undefined)}>
      {event ? (
        <DialogContent closeLabel={t('common.close')} className="max-w-2xl">
          <EventDetail
            event={event}
            time={formatters.instant(event.occurred_at)}
            preciseTime={formatters.instantPrecise(event.occurred_at)}
          />
        </DialogContent>
      ) : null}
    </Dialog>
  );
}

/** `time` (to the minute) heads the dialog; the detail row shows seconds. Both in company time. */
function EventDetail({ event, time, preciseTime }: { event: AuditEvent; time: string; preciseTime: string }) {
  const { t } = useAdminTranslation();
  const rows = changeRows(event);
  const action = actionLabel(t, event.action);
  return (
    <>
      <DialogTitle>{t('audit.detail.title', { action, time })}</DialogTitle>
      <DialogDescription className="sr-only">{t('audit.subtitle')}</DialogDescription>
      <dl className="grid gap-x-6 gap-y-3 text-sm sm:grid-cols-2">
        <DetailItem label={t('audit.detail.time')}>
          <time dateTime={event.occurred_at}>{preciseTime}</time>
        </DetailItem>
        <DetailItem label={t('audit.detail.actor')}>
          {event.actor_kind === 'USER' && event.actor_user_id ? (
            <>
              {t('audit.actor.USER')}{' '}
              <bdi dir="ltr" className="font-mono text-xs wrap-anywhere">
                {event.actor_user_id}
              </bdi>
            </>
          ) : (
            t(`audit.actor.${event.actor_kind}`)
          )}
        </DetailItem>
        <DetailItem label={t('audit.detail.record')}>{recordLabel(t, event)}</DetailItem>
        <DetailItem label={t('audit.detail.record_id')}>
          <Mono value={event.entity_id} />
        </DetailItem>
        <DetailItem label={t('audit.detail.ip')}>
          <Mono value={event.ip} />
        </DetailItem>
        <DetailItem label={t('audit.detail.ref')}>
          {event.request_id ? <CopyableReference value={event.request_id} /> : <Mono value={null} />}
        </DetailItem>
      </dl>

      {event.has_encrypted_values ? (
        <InlineMessage>
          <span className="inline-flex items-center gap-2">
            <ShieldIcon className="size-4 shrink-0" aria-hidden="true" />
            {t('audit.detail.encrypted')}
          </span>
        </InlineMessage>
      ) : null}

      <section aria-labelledby="audit-changes-heading" className="flex flex-col gap-2">
        <h3 id="audit-changes-heading" className="font-semibold">
          {t('audit.detail.changes')}
        </h3>
        {rows.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('audit.detail.no_changes')}</p>
        ) : (
          <div className="relative overflow-x-auto rounded-card border border-border">
            <table className="w-full text-sm">
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className="px-3 py-2 text-start font-medium">
                    {t('audit.detail.field')}
                  </th>
                  <th scope="col" className="px-3 py-2 text-start font-medium">
                    {t('audit.detail.before')}
                  </th>
                  <th scope="col" className="px-3 py-2 text-start font-medium">
                    {t('audit.detail.after')}
                  </th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.field} className="border-t border-border align-top">
                    <th scope="row" className="px-3 py-2 text-start font-normal">
                      <FieldName entityType={event.entity_type} field={row.field} />
                    </th>
                    <td className="px-3 py-2">
                      <ValueText value={row.before} present={row.hasBefore} />
                    </td>
                    <td className="px-3 py-2">
                      <ValueText value={row.after} present={row.hasAfter} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}

/** A changed field: its on-screen label, with the stored code small underneath (support / exports). */
function FieldName({ entityType, field }: { entityType: string; field: string }) {
  const { t, i18n } = useAdminTranslation();
  const key = fieldLabelKey(entityType, field);
  const code = (
    <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">
      {field}
    </bdi>
  );
  if (!key || !i18n.exists(key, { ns: 'admin' })) return code;
  return (
    <span className="flex flex-col gap-0.5">
      <span>{t(key as never)}</span>
      {code}
    </span>
  );
}

function DetailItem({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-muted-foreground">{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Mono({ value }: { value: string | null }) {
  const { t } = useAdminTranslation();
  if (!value) return <span className="text-muted-foreground">{t('audit.detail.unknown')}</span>;
  return (
    <bdi dir="ltr" className="font-mono text-xs wrap-anywhere">
      {value}
    </bdi>
  );
}

function CopyableReference({ value }: { value: string }) {
  const { t } = useAdminTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <span className="inline-flex flex-wrap items-center gap-2">
      <Mono value={value} />
      <Button
        type="button"
        variant="ghost"
        size="sm"
        onClick={() => {
          void navigator.clipboard?.writeText(value).then(() => setCopied(true));
        }}
      >
        {copied ? <CheckIcon aria-hidden="true" /> : <CopyIcon aria-hidden="true" />}
        {copied ? t('audit.detail.copied') : t('audit.detail.copy')}
      </Button>
    </span>
  );
}
