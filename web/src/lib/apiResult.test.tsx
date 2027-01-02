import { act, renderHook, waitFor } from '@testing-library/react';
import { expect, it } from 'vitest';
import { useApiLoad } from './apiResult';

it('what is set for earlier inputs is dropped, however late it comes (q1036-5)', async () => {
  const load = (id: string) => Promise.resolve({ data: `read ${id}`, response: new Response() });
  const { result, rerender } = renderHook(({ id }) => useApiLoad(() => load(id), [id]), { initialProps: { id: 'A' } });
  await waitFor(() => expect(result.current.state).toEqual({ status: 'ready', data: 'read A' }));
  const ofA = result.current.setData;
  act(() => ofA('saved A'));
  expect(result.current.state).toEqual({ status: 'ready', data: 'saved A' });
  rerender({ id: 'B' });
  await waitFor(() => expect(result.current.state).toEqual({ status: 'ready', data: 'read B' }));
  act(() => ofA('late A'));
  expect(result.current.state).toEqual({ status: 'ready', data: 'read B' });
  act(() => result.current.setData('saved B'));
  expect(result.current.state).toEqual({ status: 'ready', data: 'saved B' });
  // Read again by the button, the inputs are the same.
  const ofB = result.current.setData;
  act(() => result.current.reload());
  expect(result.current.setData).toBe(ofB);
});
