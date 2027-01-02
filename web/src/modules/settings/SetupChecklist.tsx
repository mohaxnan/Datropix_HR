import { CheckCircle2Icon, CircleIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { SaveFailureMessage } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { type SetupStepStatus, sectionDef } from './settingsSections';
import { ForwardChevron } from './settingsUi';

/**
 * The company setup checklist (spec 08 §3): ordered steps, each ticked by the SERVER from data (D4),
 * with why it matters and a link to its section. «إخفاء القائمة» stores `setup.checklist_hidden`
 * (the server lets only `platform.settings.update` change it; a refusal is said plainly).
 */
export function SetupChecklist({
  steps,
  open,
  onOpenChange,
  onHidden,
}: {
  steps: readonly SetupStepStatus[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onHidden: () => void;
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const [hiding, setHiding] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function hide() {
    setHiding(true);
    setFailure(null);
    const outcome = await callApi(() =>
      client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: 'setup.checklist_hidden', value: true }] } }),
    );
    setHiding(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    onHidden();
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DrawerContent closeLabel={t('common.close')} className="gap-4 overflow-y-auto p-6">
        <DialogTitle className="text-lg font-semibold">{t('hub.setup.title')}</DialogTitle>
        <DialogDescription className="text-sm text-muted-foreground">{t('hub.setup.intro')}</DialogDescription>
        <ol className="flex flex-col divide-y divide-border">
          {steps.map(({ step, section, done }) => {
            const def = sectionDef(section);
            return (
              <li key={step} className="flex items-start gap-3 py-3">
                {done ? (
                  <CheckCircle2Icon className="mt-0.5 size-5 shrink-0 text-success-fg" aria-hidden="true" />
                ) : (
                  <CircleIcon className="mt-0.5 size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
                )}
                <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className="font-medium">
                    {t(`hub.setup.step.${step}`)}
                    <span className="sr-only">
                      {' '}
                      ({done ? t('hub.setup.done') : t('hub.setup.todo')})
                    </span>
                  </span>
                  <span className="text-sm text-muted-foreground">{t(`hub.setup.why.${step}`)}</span>
                </div>
                {def ? (
                  <Link
                    // The step asks for the current insurance rates.
                    href={step === 'PAY_COMPONENTS' ? '/admin/settings/social-insurance' : def.href}
                    className="inline-flex min-h-11 shrink-0 items-center gap-1 rounded-input px-2 text-sm font-medium text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                    aria-label={`${t('hub.setup.open')}: ${t(`hub.setup.step.${step}`)}`}
                  >
                    {t('hub.setup.open')}
                    <ForwardChevron />
                  </Link>
                ) : null}
              </li>
            );
          })}
        </ol>
        {/* The server lets any holder of `platform.settings.update` hide it (M9): the refusal names that right. */}
        {failure?.kind === 'denied' ? (
          <InlineMessage tone="danger" role="alert">
            {t('hub.setup.hide_failed')}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
        <Button type="button" variant="outline" className="self-start" disabled={hiding} onClick={() => void hide()}>
          {t('hub.setup.hide')}
        </Button>
      </DrawerContent>
    </Dialog>
  );
}
