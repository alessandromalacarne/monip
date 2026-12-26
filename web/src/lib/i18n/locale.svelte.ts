import { messages, SUPPORTED_LOCALES } from './index';
import type { Locale, MessageKey } from './index';

export { SUPPORTED_LOCALES };
export type { Locale, MessageKey };

export const LOCALE_STORAGE_KEY = 'monip:locale';
export const DEFAULT_LOCALE: Locale = 'en';

function isLocale(value: string | null): value is Locale {
  return (
    value !== null && (SUPPORTED_LOCALES as readonly string[]).includes(value)
  );
}

/**
 * Pick the locale: a valid stored choice wins, otherwise the first browser
 * language we support (any `pt*` maps to `pt-BR`, any `en*` to `en`), and
 * finally English.
 */
export function resolveLocale(
  stored: string | null,
  languages: readonly string[],
): Locale {
  if (isLocale(stored)) {
    return stored;
  }
  for (const language of languages) {
    const tag = language?.toLowerCase() ?? '';
    if (tag.startsWith('pt')) {
      return 'pt-BR';
    }
    if (tag.startsWith('en')) {
      return 'en';
    }
  }
  return DEFAULT_LOCALE;
}

function readStoredLocale(): string | null {
  if (typeof window === 'undefined') {
    return null;
  }
  try {
    return window.localStorage.getItem(LOCALE_STORAGE_KEY);
  } catch {
    return null;
  }
}

function browserLanguages(): readonly string[] {
  if (typeof navigator === 'undefined') {
    return [];
  }
  return navigator.languages?.length
    ? [...navigator.languages]
    : [navigator.language];
}

function detectInitialLocale(): Locale {
  return resolveLocale(readStoredLocale(), browserLanguages());
}

let currentLocale = $state<Locale>(detectInitialLocale());

if (typeof document !== 'undefined') {
  // svelte-ignore state_referenced_locally
  document.documentElement.lang = currentLocale;
}

/** The active locale. Reading it inside a component tracks locale changes. */
export function getLocale(): Locale {
  return currentLocale;
}

export function setLocale(locale: Locale): void {
  currentLocale = locale;
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
    } catch {
      // Persistence is a nicety; the in-memory choice still applies.
    }
  }
  if (typeof document !== 'undefined') {
    document.documentElement.lang = locale;
  }
}

const pluralRules: Record<Locale, Intl.PluralRules> = {
  en: new Intl.PluralRules('en'),
  'pt-BR': new Intl.PluralRules('pt-BR'),
};

function pluralCategory(locale: Locale, count: number): string {
  return pluralRules[locale].select(count);
}

function lookup(
  locale: Locale,
  key: string,
  count?: number,
): string | undefined {
  const catalogue = messages[locale] as Record<string, string>;
  if (count !== undefined) {
    const variant = `${key}_${pluralCategory(locale, count)}`;
    if (variant in catalogue) {
      return catalogue[variant];
    }
    const fallbackVariant = `${key}_other`;
    if (fallbackVariant in catalogue) {
      return catalogue[fallbackVariant];
    }
  }
  return catalogue[key];
}

function interpolate(
  template: string,
  params: Record<string, string | number>,
): string {
  return template.replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    name in params ? String(params[name]) : placeholder,
  );
}

/**
 * Translate `key` in the active locale, falling back to English and finally
 * to the key itself. When `params` carries a numeric `count` and the key has
 * `_one`/`_other` variants, the variant follows the locale's plural rules.
 * `{name}` placeholders are filled from `params`.
 */
export function t(
  key: MessageKey,
  params: Record<string, string | number> = {},
): string {
  const locale = currentLocale;
  const count = typeof params.count === 'number' ? params.count : undefined;
  const template =
    lookup(locale, key, count) ?? lookup(DEFAULT_LOCALE, key, count) ?? key;
  return interpolate(template, params);
}
