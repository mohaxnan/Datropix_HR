import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { I18nextProvider } from 'react-i18next';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AppErrorBoundary } from './AppErrorBoundary';
import { LOCALE_STORAGE_KEY, createI18n } from './i18n';

function Broken(): never {
  throw new Error('render failed');
}

function renderBroken(onReload = vi.fn()) {
  render(
    <I18nextProvider i18n={createI18n()}>
      <AppErrorBoundary onReload={onReload}>
        <Broken />
      </AppErrorBoundary>
    </I18nextProvider>,
  );
  return onReload;
}

describe('AppErrorBoundary (UX review finding 11)', () => {
  const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  afterEach(() => consoleError.mockClear());

  it('shows an Arabic message instead of a blank page, and reloads on request', async () => {
    const onReload = renderBroken();
    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('حدث خطأ غير متوقع');

    await userEvent.setup().click(screen.getByRole('button', { name: 'إعادة تحميل الصفحة' }));
    expect(onReload).toHaveBeenCalledOnce();
  });

  it('shows the English message when English is chosen', () => {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, 'en');
    renderBroken();
    expect(screen.getByRole('alert')).toHaveTextContent('Something went wrong');
    expect(screen.getByRole('button', { name: 'Reload page' })).toBeInTheDocument();
  });

  it('logs the error name and message only', () => {
    renderBroken();
    expect(consoleError).toHaveBeenCalledWith('Unhandled UI error', 'Error', 'render failed', expect.any(String));
  });

  it('renders children when nothing throws', () => {
    render(
      <I18nextProvider i18n={createI18n()}>
        <AppErrorBoundary>
          <p>ok</p>
        </AppErrorBoundary>
      </I18nextProvider>,
    );
    expect(screen.getByText('ok')).toBeInTheDocument();
  });
});
