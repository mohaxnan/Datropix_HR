import { type DependencyList, useEffect, useRef, useState } from 'react';
import { type ClientResult, callApi } from '@/lib/apiResult';

export type BatchItem<T> = { status: 'ready'; data: T } | { status: 'failed' };

/** How many calls run at the same time (kind to the API; 40 employees ≈ 5 rounds). */
export const BATCH_CONCURRENCY = 8;

/**
 * One call per key (e.g. per employee) with limited concurrency; results arrive as they come.
 * Used where the API has no list endpoint yet (backlog: company-wide day endpoint).
 */
export function useBatchLoad<T>(keys: readonly string[], load: (key: string) => Promise<ClientResult<T>>, deps: DependencyList) {
  const [results, setResults] = useState<ReadonlyMap<string, BatchItem<T>>>(new Map());
  const [attempt, setAttempt] = useState(0);
  const loadRef = useRef(load);
  // Declared before the loading effect, so it runs first: the effect below always calls the latest `load`.
  useEffect(() => {
    loadRef.current = load;
  });
  const keyList = keys.join('|');

  useEffect(() => {
    let active = true;
    setResults(new Map());
    const queue = keyList ? keyList.split('|') : [];
    async function worker() {
      while (active && queue.length > 0) {
        const key = queue.shift()!;
        const outcome = await callApi(() => loadRef.current(key));
        if (!active) return;
        setResults((prev) => {
          const next = new Map(prev);
          next.set(key, outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed' });
          return next;
        });
      }
    }
    for (let i = 0; i < Math.min(BATCH_CONCURRENCY, queue.length); i += 1) void worker();
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the caller lists the inputs of `load`
  }, [keyList, attempt, ...deps]);

  const done = results.size >= keys.length;
  const failed = [...results.values()].filter((item) => item.status === 'failed').length;
  return { results, done, failed, retry: () => setAttempt((n) => n + 1) };
}
