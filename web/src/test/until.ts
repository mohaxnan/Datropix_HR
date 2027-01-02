import { vi } from 'vitest';

/** How long a test waits for something to come before it fails, in ms; see `setup.ts`. */
export const WAIT_LIMIT = 5_000;

/** `vi.waitFor` with that limit: the setting of Testing Library is not its own, which stays at 1000 ms. */
export const until = <T>(check: () => T | Promise<T>): Promise<T> => vi.waitFor(check, { timeout: WAIT_LIMIT });
