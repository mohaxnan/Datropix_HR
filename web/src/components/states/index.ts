// Shared screen states (QUALITY.md §E, design-system.md §1.3): every screen uses these for
// loading / empty / error / permission-denied / stale data instead of building its own.
export { StatePanel, type StatePanelProps, type StateTone } from './StatePanel';
export {
  DeniedState,
  EmptyState,
  ErrorState,
  LoadingSpinner,
  LoadingState,
  type DeniedStateProps,
  type EmptyStateProps,
  type ErrorStateProps,
  type LoadingStateProps,
} from './states';
export { StaleNotice, type StaleNoticeProps } from './StaleNotice';
export { ApiFailureState, SaveFailureMessage } from './ApiFailureState';
export { KNOWN_ERROR_CODES, errorMessageKey, isKnownErrorCode, type KnownErrorCode } from './errorMessage';
