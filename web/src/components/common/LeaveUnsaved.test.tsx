import { act, screen, waitFor } from '@testing-library/react';
import { StrictMode, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Link } from '@/app/router';
import { fakeApi, renderScreen } from '@/test/fakeApi';
import { LeaveUnsaved } from './LeaveUnsaved';

// Two parts of one page that each ask before something unsaved is lost.

const FROM = '/from';
const PAGE = '/page';
const here = () => window.location.pathname;
const back = () => act(() => window.history.back());

function Part({ name, start = false }: { name: string; start?: boolean }) {
  const [unsaved, setUnsaved] = useState(start);
  return (
    <>
      <LeaveUnsaved when={unsaved} />
      <button type="button" onClick={() => setUnsaved(!unsaved)}>
        {name}
      </button>
    </>
  );
}

function Page({ start = false }: { start?: boolean }) {
  const [round, setRound] = useState(0);
  return (
    <>
      <Part name="first" start={start} />
      <Part key={round} name="second" />
      <button type="button" onClick={() => setRound(round + 1)}>
        anew
      </button>
      <Link href="/away">away</Link>
    </>
  );
}

function open(page = <Page />) {
  const { user } = renderScreen(page, { client: fakeApi({}).client, locale: 'en' });
  const press = (name: string) => user.click(screen.getByRole('button', { name }));
  return { user, press, away: () => user.click(screen.getByRole('link', { name: 'away' })) };
}
const question = () => screen.findByRole('dialog', { name: 'You have unsaved changes' });

beforeEach(() => {
  window.history.replaceState(null, '', FROM);
  window.history.pushState(null, '', PAGE);
});
afterEach(() => window.history.replaceState(null, '', '/'));

describe('two guards on one page', () => {
  it.each([
    ['first', 'second'],
    ['second', 'first'],
  ])('the %s was changed and is saved, the %s is not: a link and Back ask, once', async (saved, unsaved) => {
    const { press, away } = open();
    await press(saved);
    await press(saved);
    await press(unsaved);
    await away();
    await question();
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(here()).toBe(PAGE);
    await press('Stay on the page');
    back();
    await question();
    expect(here()).toBe(PAGE);
    await press('Leave without saving');
    await waitFor(() => expect(here()).toBe(FROM));
  });

  it('with both unsaved one answer is enough, and one entry of the page is left behind', async () => {
    const { press, away } = open();
    await press('first');
    await press('second');
    await away();
    await question();
    await press('Leave without saving');
    await waitFor(() => expect(here()).toBe('/away'));
    expect(screen.queryByRole('dialog')).toBeNull();
    back();
    await waitFor(() => expect(here()).toBe(PAGE));
  });

  it('with both saved nothing is asked', async () => {
    const { press } = open();
    for (const name of ['first', 'second', 'first', 'second']) await press(name);
    back();
    await waitFor(() => expect(here()).toBe(FROM));
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

it('a part that is made anew after saving does not put the page into the history again', async () => {
  const { press } = open(<Alone />);
  await press('only');
  await press('anew');
  await press('only');
  await press('only');
  back();
  await waitFor(() => expect(here()).toBe(FROM));
});

function Alone() {
  const [round, setRound] = useState(0);
  return (
    <>
      <Part key={round} name="only" />
      <button type="button" onClick={() => setRound(round + 1)}>
        anew
      </button>
    </>
  );
}

it('unsaved from the start, with effects that run twice: the page stands twice in the history, not three times', async () => {
  const { press, away } = open(
    <StrictMode>
      <Page start />
    </StrictMode>,
  );
  await away();
  await question();
  await press('Leave without saving');
  await waitFor(() => expect(here()).toBe('/away'));
  back();
  await waitFor(() => expect(here()).toBe(PAGE));
  back();
  await waitFor(() => expect(here()).toBe(FROM));
});
