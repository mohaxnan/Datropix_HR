import { Component, type ComponentType, type ReactNode, Suspense, lazy } from 'react';
import { usePathname } from '../router';

type BoundaryProps = { resetKey: string; onFailure: () => void; instead: ReactNode; children: ReactNode };
type BoundaryState = { failed: boolean; failedAt: string | null };

/**
 * Quiet boundary of one shell control: if its code fails to load (a bad network, or a chunk gone after a deploy),
 * only that control disappears; the shell and the page keep working. The next navigation tries again.
 */
class QuietControlBoundary extends Component<BoundaryProps, BoundaryState> {
  state: BoundaryState = { failed: false, failedAt: null };

  static getDerivedStateFromError(): Partial<BoundaryState> {
    return { failed: true };
  }

  static getDerivedStateFromProps(props: BoundaryProps, state: BoundaryState): Partial<BoundaryState> | null {
    return state.failedAt !== null && props.resetKey !== state.failedAt ? { failed: false, failedAt: null } : null;
  }

  componentDidCatch() {
    this.props.onFailure();
    this.setState({ failedAt: this.props.resetKey });
  }

  render() {
    return this.state.failed ? this.props.instead : this.props.children;
  }
}

/**
 * A shell control whose code loads after the start-up JS: `placeholder` holds its place meanwhile. React keeps a
 * failed `lazy()` failed for good, so a failure swaps in a fresh `lazy()` for the next try.
 */
export function deferredControl<P extends object>(
  load: () => Promise<ComponentType<P>>,
  placeholder: ReactNode,
  /** Shown when its code cannot be loaded, where leaving the place empty would take something needed away. */
  instead: ReactNode = null,
): ComponentType<P> {
  // The cast: `lazy()`'s props type stays unresolved for a generic P; the component it returns takes exactly P.
  const fresh = () => lazy(async () => ({ default: await load() })) as ComponentType<P>;
  const current = { Loaded: fresh() };
  const renew = () => {
    current.Loaded = fresh();
  };
  function DeferredControl(props: P) {
    const pathname = usePathname();
    return (
      <QuietControlBoundary resetKey={pathname} onFailure={renew} instead={instead}>
        <Suspense fallback={placeholder}>
          <current.Loaded {...props} />
        </Suspense>
      </QuietControlBoundary>
    );
  }
  return DeferredControl;
}
