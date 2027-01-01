// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from './api';
import { clearToken, saveToken } from './token';

function stubFetch() {
  const fetchMock = vi.fn(
    async (_input: RequestInfo | URL) =>
      new Response(JSON.stringify([]), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      }),
  );
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

function setApiBase(value: string | undefined) {
  const host = window as unknown as Record<string, unknown>;
  if (value === undefined) {
    delete host.__MONIP_API_BASE__;
  } else {
    host.__MONIP_API_BASE__ = value;
  }
}

function fetchedUrl(fetchMock: ReturnType<typeof stubFetch>): string {
  const [input] = fetchMock.mock.calls[0];
  return String(input);
}

describe('api base URL', () => {
  beforeEach(() => {
    clearToken();
    saveToken('dummy-token');
    setApiBase(undefined);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('defaults to same-origin relative paths', async () => {
    const fetchMock = stubFetch();

    await api.listAccounts();

    expect(fetchedUrl(fetchMock)).toBe('/api/accounts');
  });

  it('prefixes a configured base and trims its trailing slash', async () => {
    // A remote-mode seam: the desktop shell (or a future settings page)
    // sets __MONIP_API_BASE__ before the app loads. Dummy loopback only.
    setApiBase('http://127.0.0.1:9999/');
    const fetchMock = stubFetch();

    await api.listAccounts();

    expect(fetchedUrl(fetchMock)).toBe('http://127.0.0.1:9999/api/accounts');
  });
});
