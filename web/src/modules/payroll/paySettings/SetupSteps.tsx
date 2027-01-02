import { type RefObject, useEffect, useRef } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { StepHead, Stepper } from '../landing/Stepper';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SettingsHead } from './SettingsHead';
import { useSettingsGroup, withSetup } from './settingsGroup';

/** The steps of the set-up, in their order: each is the tab of the pay components with the same name. */
export const SETUP_STEPS = ['allowances', 'loans', 'additions', 'deductions'] as const;
export type SetupStep = (typeof SETUP_STEPS)[number];

const HOME = '/admin/settings/pay-components';
export const setupHref = (step: SetupStep) => withSetup(`${HOME}?tab=${step}`);

/** In place of the head with the tabs: the pay components one after the other. What is changed in a step is saved there, as on its tab. */
export function SetupHead({ steps, step, asked }: { /** Those this reader may open. */ steps: readonly SetupStep[]; step: SetupStep; /** The step a button was pressed for: its heading takes the focus. */ asked: RefObject<SetupStep | null> }) {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (asked.current !== step) return;
    asked.current = null;
    heading.current?.focus();
  }, [asked, step]);
  const at = steps.indexOf(step);
  const before = steps[at - 1];
  const after = steps[at + 1];
  const components = { title: t('paySettings.menu.components'), href: HOME };
  // `keep` keeps the set-up in the address; the way out of it is a plain one.
  const to = (next: SetupStep) => ({ href: keep(`${HOME}?tab=${next}`), onClick: () => void (asked.current = next) });
  return (
    <>
      <SettingsHead
        title={t('paySettings.setup.title')}
        about={t('paySettings.setup.saved')}
        above={components}
        part={t(`paySettings.setup.step.${step}`)}
        actions={
          <>
            <Button asChild className="max-md:h-11">
              {after ? <Link {...to(after)}>{t('landing.create.next')}</Link> : <Link href={HOME}>{t('paySettings.setup.confirm')}</Link>}
            </Button>
            <Button asChild variant="outline" className="max-md:h-11">
              {before ? <Link {...to(before)}>{t('landing.create.back')}</Link> : <Link href={HOME}>{t('landing.create.back')}</Link>}
            </Button>
          </>
        }
      />
      <Stepper label={t('paySettings.setup.steps')} names={steps.map((one) => t(`paySettings.setup.step.${one}`))} current={at} />
      <div className="mb-4">
        <StepHead title={t(`paySettings.setup.head.${step}`)} text={t(`paySettings.setup.about.${step}`)} headingRef={heading} />
      </div>
    </>
  );
}
