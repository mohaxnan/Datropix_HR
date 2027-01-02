import { act, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { until } from '@/test/until';
import { navigate } from '../router';
import { deferredControl } from './deferredControl';

function MenuButton({ label }: { label: string }) {
  return <button type="button">{label}</button>;
}

const placeholder = <span data-testid="placeholder" />;

describe('deferredControl (q785-5)', () => {
  beforeEach(() => {
    window.history.replaceState(null, '', '/');
    // React reports the caught chunk error on the console; the test checks the screen instead.
    vi.spyOn(console, 'error').mockImplementation(() => {});
  });
  afterEach(() => vi.restoreAllMocks());

  it('shows the placeholder, then the control', async () => {
    const Control = deferredControl(() => Promise.resolve(MenuButton), placeholder);
    render(<Control label="Menu" />);
    expect(screen.getByTestId('placeholder')).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Menu' })).toBeInTheDocument();
    expect(screen.queryByTestId('placeholder')).toBeNull();
  });

  it('hides only the control when its chunk fails, and tries again on the next navigation', async () => {
    const load = vi
      .fn<() => Promise<typeof MenuButton>>()
      .mockRejectedValueOnce(new TypeError('Failed to fetch dynamically imported module'))
      .mockResolvedValue(MenuButton);
    const Control = deferredControl(load, placeholder);
    render(
      <div>
        <p>Page content</p>
        <Control label="Menu" />
      </div>,
    );

    await until(() => expect(screen.queryByTestId('placeholder')).toBeNull());
    expect(screen.queryByRole('button', { name: 'Menu' })).toBeNull();
    expect(screen.getByText('Page content')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(1);

    act(() => navigate('/people/employees'));
    expect(await screen.findByRole('button', { name: 'Menu' })).toBeInTheDocument();
    expect(screen.getByText('Page content')).toBeInTheDocument();
    expect(load).toHaveBeenCalledTimes(2);
  });
});
