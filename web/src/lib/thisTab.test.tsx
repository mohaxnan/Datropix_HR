import { renderHook } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { forgetThisTab, useKeptInTab } from './thisTab';

afterEach(() => vi.restoreAllMocks());

it('keeps it for the next page of this tab, and signing out takes it away', () => {
  const one = renderHook(() => useKeptInTab<number[]>('sent'));
  one.result.current.keep([1]);
  one.unmount();
  const next = renderHook(() => useKeptInTab<number[]>('sent')).result.current;
  expect(next.read()).toEqual([1]);
  forgetThisTab();
  expect(next.read()).toBeNull();
});

it('keeps it as long as the page where the browser stores nothing', () => {
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('blocked');
  });
  const { current } = renderHook(() => useKeptInTab<number[]>('sent')).result;
  current.keep([2]);
  expect(current.read()).toEqual([2]);
  current.drop();
  expect(current.read()).toBeNull();
});
