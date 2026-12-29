import { render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { useCurrentInView } from './useCurrentInView';

afterEach(() => vi.restoreAllMocks());

function Strip({ current }: { current: string }) {
  const strip = useCurrentInView<HTMLElement>(current);
  return (
    <nav ref={strip}>
      {['one', 'two'].map((name) => (
        <a key={name} href={`#${name}`} aria-current={name === current ? 'page' : undefined}>
          {name}
        </a>
      ))}
    </nav>
  );
}

const rect = (x: number, width: number) => ({ x, width }) as DOMRect;

it('moves the strip to the entry that is open, and only when the strip is wider than its place', () => {
  const wide = vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockReturnValue(300);
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(300);
  // From right to left: the second entry sticks out on the other side.
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    return this.tagName === 'NAV' ? rect(0, 300) : this.textContent === 'two' ? rect(-60, 100) : rect(200, 100);
  });
  const view = render(<Strip current="one" />);
  expect(screen.getByRole('navigation').scrollLeft).toBe(0);
  wide.mockReturnValue(400);
  view.rerender(<Strip current="two" />);
  expect(screen.getByRole('navigation').scrollLeft).toBe(-160);
});
