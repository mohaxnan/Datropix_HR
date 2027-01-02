import '@testing-library/jest-dom/vitest';
import { cleanup, configure } from '@testing-library/react';
import { afterEach } from 'vitest';
import { WAIT_LIMIT } from './until';

// How long findBy… and waitFor wait before they give up (default 1000 ms): a loaded CI machine needs more for the first drawing of a
// page or of a part loaded on demand. Nothing waits longer for it when the answer comes. Together with `testTimeout` (vite.config.ts).
configure({ asyncUtilTimeout: WAIT_LIMIT });

// jsdom lacks APIs that Radix and Motion probe for.
if (!window.matchMedia) {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList;
}
if (!globalThis.ResizeObserver) {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}
for (const method of ['hasPointerCapture', 'releasePointerCapture', 'setPointerCapture', 'scrollIntoView'] as const) {
  if (!(method in Element.prototype)) {
    Object.defineProperty(Element.prototype, method, { value: () => false, configurable: true });
  }
}

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  window.sessionStorage.clear();
  // What a page left in its address and its entry of the history is not for the next test.
  window.history.replaceState(null, '', window.location.pathname);
  document.documentElement.removeAttribute('dir');
  document.documentElement.removeAttribute('lang');
});
