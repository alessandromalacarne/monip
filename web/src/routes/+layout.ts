import { redirect } from '@sveltejs/kit';
import { api } from '../lib/api';
import { loadToken } from '../lib/token';
import type { LayoutLoad } from './$types';

export const ssr = false;
export const prerender = false;

export const load: LayoutLoad = async ({ url }) => {
  const token = loadToken();
  if (!token && url.pathname !== '/login') {
    redirect(303, '/login');
  }
  if (token && url.pathname === '/login') {
    redirect(303, '/');
  }
  return {
    token,
    pluggyEnabled: token ? await loadPluggyEnabled(token) : false,
  };
};

// The flag is a compile-time constant of the server build, so one resolved
// answer per token is enough for the page's lifetime: later loads reuse it
// instead of refetching (a transient failure then cannot flip the nav off
// mid-session). Rejections are not cached and retry on the next load.
let cachedPluggyEnabled: { token: string; pluggyEnabled: boolean } | null =
  null;

async function loadPluggyEnabled(token: string): Promise<boolean> {
  if (cachedPluggyEnabled?.token === token) {
    return cachedPluggyEnabled.pluggyEnabled;
  }
  try {
    const pluggyEnabled = (await api.getFeatures()).pluggy;
    cachedPluggyEnabled = { token, pluggyEnabled };
    return pluggyEnabled;
  } catch (err) {
    console.warn('Could not load /api/features; hiding the Pluggy page', err);
    return false;
  }
}
