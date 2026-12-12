import { BadgeCheckIcon, BanIcon, CircleHelpIcon, type LucideIcon, SearchIcon, TimerIcon, TriangleAlertIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useState } from 'react';
import { navigate, usePathname } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type CallOutcome, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { AuthLayout } from '@/modules/auth/AuthLayout';
import { lettersApi } from './lettersApi';
import { tidyVerificationCode, verifyOutcome } from './lettersModel';
import type { LetterVerification } from './lettersTypes';
import { LETTERS_PATHS, readVerifyPath } from './paths';
import { useLettersTranslation } from './useLettersTranslation';

type Tone = 'success' | 'warning' | 'danger' | 'info';

const toneClasses: Record<Tone, string> = {
  success: 'border-success-border bg-success-bg text-success-fg',
  warning: 'border-warning-border bg-warning-bg text-warning-fg',
  danger: 'border-danger-border bg-danger-bg text-danger-fg',
  info: 'border-info-border bg-info-bg text-info-fg',
};

/** One result box: icon shape + heading + text (never colour alone). */
function ResultBox({ tone, icon: Icon, title, children }: { tone: Tone; icon: LucideIcon; title: string; children?: ReactNode }) {
  return (
    <div className={cn('flex items-start gap-3 rounded-card border p-4', toneClasses[tone])}>
      <Icon className="mt-0.5 size-6 shrink-0" aria-hidden="true" />
      <div className="flex flex-col gap-1">
        <h2 className="text-base font-semibold">{title}</h2>
        {children}
      </div>
    </div>
  );
}

/**
 * `/verify/<code>` — PUBLIC (no sign-in): the QR code on an HR letter points here. Shows only what
 * the API returns — valid or not, the letter type and the issue date — never who it is for.
 * `/verify` alone shows the form to type the code printed on the letter.
 */
export function VerifyLetterPage() {
  const { t } = useLettersTranslation();
  const pathname = usePathname();
  const code = readVerifyPath(pathname);
  const [typed, setTyped] = useState(() => tidyVerificationCode(code));
  const [empty, setEmpty] = useState(false);

  function submit(event: FormEvent) {
    event.preventDefault();
    const next = tidyVerificationCode(typed);
    setEmpty(!next);
    if (next) navigate(LETTERS_PATHS.verifyCode(next));
  }

  return (
    <AuthLayout title={t('verify.title')}>
      <p className="text-sm leading-relaxed text-muted-foreground">{t('verify.intro')}</p>
      {code ? <VerifyResult key={code} code={code} /> : null}
      <form noValidate onSubmit={submit} className="flex flex-col gap-3">
        <Field label={t('verify.code')} hint={t('verify.codeHint')} required error={empty ? t('form.required') : undefined}>
          {(control) => (
            <Input
              {...control}
              name="code"
              dir="ltr"
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              className="font-mono tracking-wider"
              placeholder="XXXX-XXXX-XXXX-XXXX"
              value={typed}
              onChange={(event) => setTyped(event.target.value)}
            />
          )}
        </Field>
        <Button type="submit" className="self-start">
          <SearchIcon aria-hidden="true" />
          {t('verify.submit')}
        </Button>
      </form>
      <p className="text-xs text-muted-foreground">{t('verify.privacy')}</p>
    </AuthLayout>
  );
}

function VerifyResult({ code }: { code: string }) {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [outcome, setOutcome] = useState<CallOutcome<LetterVerification> | null>(null);

  useEffect(() => {
    let active = true;
    void callApi(() => lettersApi.verify(client, code)).then((result) => {
      if (active) setOutcome(result);
    });
    return () => {
      active = false;
    };
  }, [client, code]);

  return (
    <div role="status" aria-live="polite">
      {!outcome ? (
        <LoadingState lines={2} label={t('verify.checking')} />
      ) : !outcome.ok ? (
        outcome.failure.code === 'RATE_LIMITED' ? (
          <ResultBox tone="warning" icon={TimerIcon} title={t('verify.rateLimitedTitle')}>
            <p className="text-sm">{t('verify.rateLimited')}</p>
          </ResultBox>
        ) : (
          <ResultBox tone="danger" icon={TriangleAlertIcon} title={t('verify.errorTitle')}>
            <p className="text-sm">{t('verify.error')}</p>
          </ResultBox>
        )
      ) : (
        <Answer result={outcome.data} civil={dates.civil} />
      )}
    </div>
  );
}

function Answer({ result, civil }: { result: LetterVerification; civil: (date: string) => string }) {
  const { t } = useLettersTranslation();
  const kind = verifyOutcome(result);
  const facts =
    result.letter_type || result.issued_on ? (
      <dl className="mt-1 flex flex-col gap-1 text-sm">
        {result.letter_type ? (
          <div className="flex flex-wrap gap-x-2">
            <dt className="font-medium">{t('verify.type')}:</dt>
            <dd>{t(`type.${result.letter_type}`)}</dd>
          </div>
        ) : null}
        {result.issued_on ? (
          <div className="flex flex-wrap gap-x-2">
            <dt className="font-medium">{t('verify.issuedOn')}:</dt>
            <dd>{civil(result.issued_on)}</dd>
          </div>
        ) : null}
      </dl>
    ) : null;
  if (kind === 'VALID') {
    return (
      <ResultBox tone="success" icon={BadgeCheckIcon} title={t('verify.validTitle')}>
        <p className="text-sm">{t('verify.valid')}</p>
        {facts}
      </ResultBox>
    );
  }
  if (kind === 'REVOKED') {
    return (
      // A revoked letter is simply not valid for the checker: danger tone, distinct ban icon (ux312-1).
      <ResultBox tone="danger" icon={BanIcon} title={t('verify.revokedTitle')}>
        <p className="text-sm">{t('verify.revoked')}</p>
        {facts}
      </ResultBox>
    );
  }
  return (
    <ResultBox tone="danger" icon={CircleHelpIcon} title={t('verify.notValidTitle')}>
      <p className="text-sm">{t('verify.notValid')}</p>
    </ResultBox>
  );
}
