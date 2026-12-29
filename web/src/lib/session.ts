import { goto, invalidateAll } from '$app/navigation';
import { ApiError } from './api';
import { clearToken } from './token';

/**
 * Shared expired-token handling for pages: clear the stored token and
 * redirect to login. Returns true when the error was a 401 (handled),
 * false when the caller should surface it as a page error instead.
 */
export async function handleUnauthorized(err: unknown): Promise<boolean> {
  if (err instanceof ApiError && err.status === 401) {
    clearToken();
    await invalidateAll();
    // Plain goto() strings are the app-wide convention (see eslint.config.js).
    // eslint-disable-next-line svelte/no-navigation-without-resolve
    await goto('/login');
    return true;
  }
  return false;
}
