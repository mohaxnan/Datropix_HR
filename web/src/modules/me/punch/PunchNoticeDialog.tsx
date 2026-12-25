import { useRef } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMeTranslation } from '../useMeTranslation';
import type { PunchNotice } from './punchModel';

/**
 * The self-punch privacy notice (card §4 / §4a, spec ux/18 §3): a NOTICE, not consent. Every value comes from
 * `punch-status.notice` (company, contacts, the company's retention days, "none kept"), nothing hard-coded.
 * `acknowledge` mode: «اطلعت» + «ليس الآن» (Esc and × = «ليس الآن»). `read` mode (reopened from "how we use
 * your location"): the same lines and «إغلاق» only — no second acknowledgement, no withdraw anywhere.
 * Focus starts on the title, not on «اطلعت» (D7).
 */
export function PunchNoticeDialog({
  notice,
  mode,
  updated = false,
  busy = false,
  problem = null,
  onAcknowledge,
  onClose,
}: {
  notice: PunchNotice;
  mode: 'acknowledge' | 'read';
  /** Shown again after a newer version replaced the one he had read. */
  updated?: boolean;
  busy?: boolean;
  problem?: 'versionChanged' | 'ackError' | null;
  onAcknowledge?: () => void;
  /** «ليس الآن» / «إغلاق» / Esc / ×. */
  onClose: () => void;
}) {
  const { t } = useMeTranslation();
  const pick = usePick();
  const titleRef = useRef<HTMLHeadingElement>(null);
  const company = pick(notice.company_name_ar, notice.company_name_en);
  const contact = notice.privacy_contact?.trim() || t('punch.notice.contactFallback', { company });
  const dpo = notice.dpo_contact?.trim() || null;
  const closeLabel = mode === 'read' ? t('punch.notice.close') : t('punch.notice.later');

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent
        closeLabel={closeLabel}
        className="max-w-xl"
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          titleRef.current?.focus();
        }}
      >
        <DialogTitle ref={titleRef} tabIndex={-1} className="outline-none">
          {updated ? t('punch.notice.updated') : t('punch.notice.title')}
        </DialogTitle>
        <div className="flex flex-col gap-3 text-sm leading-relaxed">
          <p>{t('punch.notice.controller', { company })}</p>
          <DialogDescription className="text-sm text-foreground">{t('punch.notice.what')}</DialogDescription>
          <p>{t('punch.notice.why')}</p>
          <p>
            {notice.keeps_outside_position
              ? t('punch.notice.kept', { count: notice.retention_days, n: notice.retention_days })
              : t('punch.notice.keptNone')}
          </p>
          <p>{t('punch.notice.who', { company })}</p>
          <p>{t('punch.notice.required')}</p>
          <p>
            {t('punch.notice.rights', { contact: '' })}
            <bdi>{contact}</bdi>
          </p>
          {dpo ? (
            <p>
              {t('punch.notice.dpo', { dpo: '' })}
              <bdi>{dpo}</bdi>
            </p>
          ) : null}
        </div>
        {problem ? (
          <InlineMessage tone={problem === 'versionChanged' ? 'warning' : 'danger'} role="alert">
            {t(`punch.notice.${problem}`)}
          </InlineMessage>
        ) : null}
        <DialogFooter>
          {mode === 'acknowledge' ? (
            <>
              <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
                {t('punch.notice.later')}
              </Button>
              <Button type="button" disabled={busy} aria-busy={busy || undefined} onClick={onAcknowledge}>
                {busy ? t('punch.notice.acking') : t('punch.notice.ack')}
              </Button>
            </>
          ) : (
            <Button type="button" variant="outline" onClick={onClose}>
              {t('punch.notice.close')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
