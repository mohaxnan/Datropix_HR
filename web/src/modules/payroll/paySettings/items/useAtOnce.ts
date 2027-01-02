import { useEffect, useRef, useState } from 'react';

/**
 * A switch saves at once: the dialog of the change sends it without a question and is not seen. It shows itself only when the change did
 * not end well, with what stands in the way and the way to try again. True = there is nothing to show.
 */
export function useAtOnce(atOnce: boolean, submit: () => Promise<unknown>): boolean {
  const [hidden, setHidden] = useState(atOnce);
  const sent = useRef(false);
  useEffect(() => {
    if (!atOnce || sent.current) return;
    sent.current = true;
    void submit().finally(() => setHidden(false));
  });
  return hidden;
}
