import type { ApiClient } from '@datropix/api-client';
import { directionOf } from '@datropix/i18n';
import type { i18n as I18nInstance } from 'i18next';
import { MotionConfig } from 'motion/react';
import { Direction } from 'radix-ui';
import type { ReactNode } from 'react';
import { I18nextProvider, useTranslation } from 'react-i18next';
import { ApiClientProvider } from '@/lib/api';
import { AppErrorBoundary } from './AppErrorBoundary';
import { currentLocale } from './i18n';

/** Radix (shadcn) primitives read direction from context, so it must follow the language. */
function DirectionFromLanguage({ children }: { children: ReactNode }) {
  const { i18n } = useTranslation();
  return <Direction.Provider dir={directionOf(currentLocale(i18n))}>{children}</Direction.Provider>;
}

export function AppProviders({
  i18n,
  apiClient,
  children,
}: {
  i18n: I18nInstance;
  apiClient: ApiClient;
  children: ReactNode;
}) {
  return (
    <I18nextProvider i18n={i18n}>
      <DirectionFromLanguage>
        <MotionConfig reducedMotion="user">
          <AppErrorBoundary>
            <ApiClientProvider client={apiClient}>{children}</ApiClientProvider>
          </AppErrorBoundary>
        </MotionConfig>
      </DirectionFromLanguage>
    </I18nextProvider>
  );
}
