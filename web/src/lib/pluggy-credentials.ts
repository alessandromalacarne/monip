import type { PluggyCredentials } from './types';

const CREDENTIALS_KEY = 'monip:pluggy-credentials';

export function loadPluggyCredentials(): PluggyCredentials | null {
  if (typeof window === 'undefined') {
    return null;
  }
  const raw = window.localStorage.getItem(CREDENTIALS_KEY);
  if (!raw) {
    return null;
  }
  try {
    const parsed = JSON.parse(raw) as PluggyCredentials;
    if (parsed.client_id && parsed.client_secret && parsed.item_id) {
      return parsed;
    }
    return null;
  } catch {
    return null;
  }
}

export function savePluggyCredentials(credentials: PluggyCredentials): void {
  window.localStorage.setItem(CREDENTIALS_KEY, JSON.stringify(credentials));
}

export function clearPluggyCredentials(): void {
  window.localStorage.removeItem(CREDENTIALS_KEY);
}
