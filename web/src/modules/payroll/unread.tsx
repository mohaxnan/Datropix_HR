import { type ReactNode, createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { usePayrollTranslation } from './usePayrollTranslation';

// A drawer or a form that says "not saved" can close by itself: the run is read again, and its person is no longer in it
// or the payslips cannot be read (q974-13). What it said then stands on the page until somebody has read it.

export interface Unread {
  /** What was not saved, and for whom. */
  title: string;
  /** Why, what exactly, and what to do now. */
  body: ReactNode;
}

const KeepContext = createContext<((message: Unread) => void) | null>(null);

/** Around everything that can close by itself; the messages stand above it, also while the page loads again. */
export function UnreadMessages({ children }: { children: ReactNode }) {
  const { t } = usePayrollTranslation();
  const [messages, setMessages] = useState<ReadonlyArray<Unread & { id: number }>>([]);
  const last = useRef(0);
  const latest = useRef<HTMLDivElement>(null);
  const keep = useCallback((message: Unread) => setMessages((prev) => [...prev, { ...message, id: ++last.current }]), []);
  const newest = messages.at(-1)?.id;
  useEffect(() => {
    if (newest === undefined) return;
    // After the closed drawer has given the focus back.
    const timer = setTimeout(() => {
      latest.current?.focus();
      latest.current?.scrollIntoView?.({ block: 'center' });
    });
    return () => clearTimeout(timer);
  }, [newest]);
  return (
    <KeepContext.Provider value={keep}>
      {messages.map(({ id, title, body }) => (
        <div key={id} ref={id === newest ? latest : undefined} tabIndex={-1} data-unread="" className="mb-4 rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <InlineMessage tone="danger" role="alert">
            <div className="flex flex-col gap-2">
              <p className="font-semibold wrap-anywhere">{title}</p>
              {body}
              <Button type="button" size="sm" variant="outline" className="w-fit max-md:h-11" onClick={() => setMessages((prev) => prev.filter((one) => one.id !== id))}>
                {t('unread.done')}
              </Button>
            </div>
          </InlineMessage>
        </div>
      ))}
      {children}
    </KeepContext.Provider>
  );
}

/**
 * For what says "not saved" itself: `message` = what the page must say when this closes before it was read; null = nothing.
 * `read()` when the user closes it; `late()` with an answer that may come after it is gone.
 */
export function useUnread(message: Unread | null) {
  const keep = useContext(KeepContext);
  const now = useRef(message);
  const gone = useRef(false);
  useEffect(() => {
    now.current = message;
  });
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      if (now.current) keep?.(now.current);
    };
  }, [keep]);
  return useMemo(
    () => ({
      read: () => {
        now.current = null;
      },
      late: (answer: Unread) => {
        if (gone.current) keep?.(answer);
        // The drawer may close before this answer was drawn.
        else now.current = answer;
      },
    }),
    [keep],
  );
}
