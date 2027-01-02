import { resources } from '@datropix/i18n';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactElement } from 'react';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { Button } from '@/components/ui/button';
import {
  DeniedState,
  EmptyState,
  ErrorState,
  KNOWN_ERROR_CODES,
  LoadingSpinner,
  LoadingState,
  StaleNotice,
  errorMessageKey,
} from './index';

function renderIn(language: 'ar' | 'en', ui: ReactElement) {
  const i18n = createI18n();
  void i18n.changeLanguage(language);
  return render(<I18nextProvider i18n={i18n}>{ui}</I18nextProvider>);
}

describe('LoadingState', () => {
  it('a turning sign with its word, announced once', () => {
    renderIn('ar', <LoadingSpinner />);
    expect(screen.getByRole('status')).toHaveTextContent(/^جار التحميل$/);
  });

  it('announces loading once, hides the skeleton shapes, and stops pulsing for reduced motion', () => {
    renderIn('ar', <LoadingState lines={4} />);
    const status = screen.getByRole('status');
    expect(status).toHaveAttribute('aria-busy', 'true');
    expect(status).toHaveTextContent('جارٍ تحميل البيانات…');
    const skeleton = screen.getByTestId('loading-skeleton');
    expect(skeleton).toHaveAttribute('aria-hidden', 'true');
    expect(skeleton.children).toHaveLength(4);
    expect(skeleton.firstElementChild?.className).toMatch(/motion-reduce:animate-none/);
  });

  it('accepts a specific label', () => {
    renderIn('en', <LoadingState label="Loading employees…" />);
    expect(screen.getByRole('status')).toHaveTextContent('Loading employees…');
  });
});

describe('EmptyState', () => {
  it('shows a default title + next step in Arabic, and an action', () => {
    renderIn('ar', <EmptyState action={<Button>إضافة موظف</Button>} />);
    expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('لا توجد بيانات بعد');
    expect(screen.getByText('عند إضافة بيانات ستظهر هنا.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'إضافة موظف' })).toBeInTheDocument();
  });

  it('can be a section-level state (h3) with custom English text', () => {
    renderIn('en', <EmptyState headingLevel={3} title="No leave requests" description="Requests you submit appear here." />);
    expect(screen.getByRole('heading', { level: 3 })).toHaveTextContent('No leave requests');
  });
});

describe('ErrorState', () => {
  it('is an alert that explains the error code in the user language and offers retry', async () => {
    const onRetry = vi.fn();
    renderIn('ar', <ErrorState code="SERVICE_UNAVAILABLE" requestId="req-01J9-abc" onRetry={onRetry} />);
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('تعذّر تحميل البيانات');
    expect(alert).toHaveTextContent('الخدمة غير متاحة مؤقتاً');
    expect(alert).toHaveTextContent('رقم المرجع للدعم: req-01J9-abc');
    await userEvent.setup().click(screen.getByRole('button', { name: 'إعادة المحاولة' }));
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it('falls back to the generic message for an unknown code, and has no retry without a handler', () => {
    renderIn('en', <ErrorState code="SOMETHING_NEW" />);
    expect(screen.getByRole('alert')).toHaveTextContent('Something went wrong while loading.');
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });

  it('keeps the request id left-to-right inside Arabic text', () => {
    renderIn('ar', <ErrorState requestId="req-42" />);
    expect(screen.getByText('req-42').tagName).toBe('BDI');
    expect(screen.getByText('req-42')).toHaveAttribute('dir', 'ltr');
  });
});

describe('DeniedState', () => {
  it('tells the user who can grant access, in both languages', () => {
    const { unmount } = renderIn('ar', <DeniedState />);
    expect(screen.getByRole('heading')).toHaveTextContent('لا تملك صلاحية لعرض هذه الصفحة');
    expect(screen.getByRole('status')).toHaveTextContent('مسؤول النظام');
    unmount();
    renderIn('en', <DeniedState />);
    expect(screen.getByRole('heading')).toHaveTextContent("You don't have access to this page");
  });
});

describe('StaleNotice', () => {
  it('shows "as of" in the user calendar and Saudi time, with refresh', async () => {
    const onRefresh = vi.fn();
    renderIn('en', <StaleNotice asOf="2026-12-03T09:05:00.000Z" onRefresh={onRefresh} />);
    expect(screen.getByRole('status')).toHaveTextContent('Data as of 23 Jumada II 1448 · 03 Dec 2026, 12:05');
    await userEvent.setup().click(screen.getByRole('button', { name: 'Refresh' }));
    expect(onRefresh).toHaveBeenCalledOnce();
  });

  it('renders in Arabic', () => {
    renderIn('ar', <StaleNotice asOf="2026-12-03T09:05:00.000Z" />);
    expect(screen.getByRole('status')).toHaveTextContent('البيانات كما في 23 جمادى الآخرة 1448 · 03 ديسمبر 2026');
  });
});

describe('error code messages', () => {
  it.each(KNOWN_ERROR_CODES)('%s has a message in ar and en', (code) => {
    const key = errorMessageKey(code);
    expect(key).toBe(`error.codes.${code}`);
    expect(resources.ar.common.error.codes[code]).toMatch(/[؀-ۿ]/);
    expect(resources.en.common.error.codes[code]).toBeTruthy();
  });
});
