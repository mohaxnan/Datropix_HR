import { Component, type ErrorInfo, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';

/** Last-resort screen when rendering throws: a clear message in the user's language + reload. */
function AppErrorFallback({ onReload }: { onReload: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-dvh items-center justify-center bg-background p-4 text-foreground">
      <div role="alert" className="w-full max-w-md rounded-card border border-border bg-card p-6 text-card-foreground">
        <h1 className="text-xl font-semibold">{t('error.title')}</h1>
        <p className="mt-2 text-muted-foreground">{t('error.description')}</p>
        <Button className="mt-4" onClick={onReload}>
          {t('error.reload')}
        </Button>
      </div>
    </div>
  );
}

type Props = { children: ReactNode; onReload?: () => void };
type State = { hasError: boolean };

/**
 * App-level error boundary (inside the i18n provider so the message is translated).
 * Screen-level error/empty/loading/denied states are separate shared components (own card).
 */
export class AppErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false };

  static getDerivedStateFromError(): State {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    // Error name/message + component stack only; never user data. Replaced by the telemetry client later.
    console.error('Unhandled UI error', error.name, error.message, info.componentStack);
  }

  render() {
    if (this.state.hasError) {
      return <AppErrorFallback onReload={this.props.onReload ?? (() => window.location.reload())} />;
    }
    return this.props.children;
  }
}
