import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useEosTranslation } from '../useEosTranslation';

/** Asked before something typed is lost. */
export function LeaveDialog({ guard }: { guard: { asking: boolean; stay: () => void; leave: () => void } }) {
  const { t } = useEosTranslation();
  if (!guard.asking) return null;
  return (
    <FormDialog
      title={t('exit.leave.title')}
      description={t('exit.leave.text')}
      saving={false}
      failure={null}
      hasErrors={false}
      onClose={guard.stay}
      onSubmit={() => {
        guard.leave();
        return false;
      }}
      submitLabel={t('exit.leave.go')}
      dismissLabel={t('exit.leave.stay')}
    />
  );
}
