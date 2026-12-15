import { redirect } from '@sveltejs/kit';
import { loadToken } from '../lib/token';
import type { LayoutLoad } from './$types';

export const ssr = false;
export const prerender = false;

export const load: LayoutLoad = ({ url }) => {
  const token = loadToken();
  if (!token && url.pathname !== '/login') {
    redirect(303, '/login');
  }
  if (token && url.pathname === '/login') {
    redirect(303, '/');
  }
  return { token };
};
