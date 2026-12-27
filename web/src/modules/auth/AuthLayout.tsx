import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { MAIN_CONTENT_ID } from '@/app/layout/AppShell';
// Deferred: the language menu's Radix code is not part of the start-up JS (RequireSession shows this frame).
import { LanguageSwitcher } from '@/app/layout/deferredControls';

/**
 * The frame of the sign-in pages (no navigation: the user is not inside a company yet):
 * product name + language at the top, one centred card with the page's h1.
 */
export function AuthLayout({ title, children }: { title: string; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-dvh flex-col bg-background text-foreground">
      <header className="flex h-(--topbar-height) shrink-0 items-center gap-2 border-b border-border bg-card px-4">
        <span className="text-base font-semibold text-primary">{t('app.productName')}</span>
        <div className="ms-auto flex items-center gap-2">
          <LanguageSwitcher />
        </div>
      </header>
      <main id={MAIN_CONTENT_ID} tabIndex={-1} className="flex flex-1 items-start justify-center p-4 outline-none md:p-10">
        <section
          aria-labelledby="auth-title"
          className="flex w-full max-w-md flex-col gap-4 rounded-card border border-border bg-card p-6 text-card-foreground"
        >
          <h1 id="auth-title" className="text-xl font-semibold leading-relaxed">
            {title}
          </h1>
          {children}
        </section>
      </main>
    </div>
  );
}
