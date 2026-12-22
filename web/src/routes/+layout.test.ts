// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';
import { load } from './+layout';
import { clearToken, saveToken } from '../lib/token';

type LoadEvent = Parameters<typeof load>[0];

function eventAt(pathname: string): LoadEvent {
  return { url: new URL(`http://localhost${pathname}`) } as LoadEvent;
}

async function redirectLocation(pathname: string): Promise<string> {
  try {
    await load(eventAt(pathname));
  } catch (err) {
    return (err as { location: string }).location;
  }
  throw new Error(`expected redirect for ${pathname}`);
}

describe('token gate (root layout load)', () => {
  beforeEach(() => clearToken());

  it('redirects to /login when no token is stored', async () => {
    await expect(redirectLocation('/transactions')).resolves.toBe('/login');
    await expect(redirectLocation('/')).resolves.toBe('/login');
  });

  it('redirects away from /login when a token is stored', async () => {
    saveToken('secret-token');
    await expect(redirectLocation('/login')).resolves.toBe('/');
  });

  it('lets the request through when a token is stored', async () => {
    saveToken('secret-token');
    await expect(Promise.resolve(load(eventAt('/accounts')))).resolves.toEqual({
      token: 'secret-token',
    });
  });
});
