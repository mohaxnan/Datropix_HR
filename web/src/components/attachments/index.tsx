// The one attachment control of all screens (T-0111 F2). A module imports only this file: the control, its rules
// and its strings arrive in their own chunk when the screen opens. How to use it: web/README.md "Attachments".
import { type ComponentType, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { AttachmentsProps } from './AttachmentControl';

export type { AttachmentsProps, AttachmentsSummary } from './AttachmentControl';
export { type HeldFile, UNSENT_OWNER_TYPE, type UnsentFiles, noUnsentFiles, unsentIds, unsentProblem } from './unsentFiles';

const loadControl = () => import('./AttachmentControl');

/**
 * Not `React.lazy`: when the chunk cannot be loaded (connection lost), `lazy` throws, and the page with the
 * half-filled form would be replaced by the error page. Here only this box says so, with a retry.
 */
export function Attachments({ load = loadControl, ...props }: AttachmentsProps & { load?: typeof loadControl }) {
  const { t } = useTranslation();
  const [Control, setControl] = useState<ComponentType<AttachmentsProps> | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;
    setFailed(false);
    load().then(
      (module) => active && setControl(() => module.default),
      () => active && setFailed(true),
    );
    return () => {
      active = false;
    };
  }, [load, attempt]);

  if (Control) return <Control key={props.ownerType} {...props} />;
  if (!failed) return <LoadingState lines={2} />;
  return (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1">{t('error.codes.NETWORK')}</span>
      <Button type="button" variant="outline" size="sm" onClick={() => setAttempt((n) => n + 1)}>
        {t('state.error.retry')}
      </Button>
    </InlineMessage>
  );
}
