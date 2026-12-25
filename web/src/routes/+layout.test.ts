// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { load } from './+layout';
import { api } from '../lib/api';
import { clearToken, saveToken } from '../lib/token';

vi.mock('../lib/api', () => ({
  api: {
    getFeatures: vi.fn(),
  },
}));

const getFeatures = api.getFeatures as unknown as ReturnType<typeof vi.fn>;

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

function resetFeatureFlag() {
  vi.clearAllMocks();
  clearToken();
  getFeatures.mockResolvedValue({ pluggy: false });
}

describe('token gate redirects (root layout load)', () => {
  beforeEach(resetFeatureFlag);

  afterEach(() => vi.restoreAllMocks());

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
      pluggyEnabled: false,
    });
  });
});

describe('pluggy flag in root layout load', () => {
  beforeEach(resetFeatureFlag);

  afterEach(() => vi.restoreAllMocks());

  it('reports pluggyEnabled from /api/features when a token is stored', async () => {
    saveToken('true-token');
    getFeatures.mockResolvedValue({ pluggy: true });

    await expect(load(eventAt('/accounts'))).resolves.toEqual({
      token: 'true-token',
      pluggyEnabled: true,
    });
    expect(getFeatures).toHaveBeenCalledTimes(1);
  });

  it('reuses the resolved flag for the same token without refetching', async () => {
    saveToken('cache-token');
    getFeatures.mockResolvedValue({ pluggy: true });

    await expect(load(eventAt('/accounts'))).resolves.toEqual({
      token: 'cache-token',
      pluggyEnabled: true,
    });
    await expect(load(eventAt('/transactions'))).resolves.toEqual({
      token: 'cache-token',
      pluggyEnabled: true,
    });
    expect(getFeatures).toHaveBeenCalledTimes(1);
  });

  it('hides pluggy and warns when /api/features fails, then retries on the next load', async () => {
    saveToken('warn-token');
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    getFeatures
      .mockRejectedValueOnce(new Error('boom'))
      .mockResolvedValue({ pluggy: true });

    await expect(load(eventAt('/accounts'))).resolves.toEqual({
      token: 'warn-token',
      pluggyEnabled: false,
    });
    expect(warn).toHaveBeenCalledTimes(1);

    // Failures are not cached: the next load retries the fetch.
    await expect(load(eventAt('/transactions'))).resolves.toEqual({
      token: 'warn-token',
      pluggyEnabled: true,
    });
    expect(getFeatures).toHaveBeenCalledTimes(2);
  });
});
