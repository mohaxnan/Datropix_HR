import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { healthyApiClient } from '@/test/apiStub';
import { PageHeader } from './PageHeader';
import { Riyal } from './Riyal';

describe('Riyal', () => {
  it('draws the symbol and keeps the word for screen readers and copy', () => {
    const { container } = render(<Riyal amount="1,250.00" unit="ر.س" />);
    expect(container).toHaveTextContent('1,250.00 ر.س');
    expect(container.querySelector('[data-slot="riyal"]')).toHaveAttribute('aria-hidden', 'true');
    expect(screen.getByText('ر.س')).toHaveClass('sr-only');
  });
});

describe('PageHeader', () => {
  it('shows the path to the page, its title, the line below and the actions', () => {
    render(
      <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>
        <ThemeScopeProvider value="payroll">
          <PageHeader title="ديسمبر" subtitle="من 1 إلى 31" path={[{ label: 'مسير الرواتب', href: '/payroll/runs' }, { label: 'ديسمبر' }]} actions={<button type="button">إرسال</button>} />
        </ThemeScopeProvider>
      </AppProviders>,
    );
    const path = screen.getByRole('navigation', { name: 'مسار الصفحة' });
    expect(within(path).getByRole('link', { name: 'مسير الرواتب' })).toHaveAttribute('href', '/payroll/runs');
    expect(within(path).getByText('ديسمبر')).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('heading', { level: 1, name: 'ديسمبر' })).toBeInTheDocument();
    expect(screen.getByText('من 1 إلى 31')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'إرسال' })).toBeInTheDocument();
  });
});
