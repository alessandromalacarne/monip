// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  getLocale,
  resolveLocale,
  setLocale,
  t,
  LOCALE_STORAGE_KEY,
} from './locale.svelte';

describe('resolveLocale', () => {
  it('prefers a valid stored locale over the browser language', () => {
    expect(resolveLocale('pt-BR', ['en-US'])).toBe('pt-BR');
    expect(resolveLocale('en', ['pt-BR'])).toBe('en');
  });

  it('ignores an invalid stored value', () => {
    expect(resolveLocale('xx', ['pt-BR'])).toBe('pt-BR');
    expect(resolveLocale('', ['en-US'])).toBe('en');
    expect(resolveLocale(null, ['en-US'])).toBe('en');
  });

  it('matches a Portuguese browser language case-insensitively', () => {
    expect(resolveLocale(null, ['pt-BR', 'en'])).toBe('pt-BR');
    expect(resolveLocale(null, ['PT-pt'])).toBe('pt-BR');
  });

  it('falls back to English when nothing matches', () => {
    expect(resolveLocale(null, ['fr-FR', 'de-DE'])).toBe('en');
    expect(resolveLocale(null, [])).toBe('en');
  });
});

describe('locale state and t()', () => {
  beforeEach(() => {
    setLocale('en');
  });

  afterEach(() => {
    setLocale('en');
    window.localStorage.removeItem(LOCALE_STORAGE_KEY);
  });

  it('translates a plain key in both locales', () => {
    expect(t('common.loading')).toBe('Loading…');
    setLocale('pt-BR');
    expect(getLocale()).toBe('pt-BR');
    expect(t('common.loading')).toBe('Carregando…');
  });

  it('interpolates named placeholders', () => {
    const label = () => t('common.showSavings', { name: 'Checking' });
    expect(label()).toBe('Show savings for Checking');
    setLocale('pt-BR');
    expect(label()).toBe('Mostrar poupanças de Checking');
  });

  it('selects the plural variant from the count parameter', () => {
    const badge = () => t('dashboard.walletBadge', { count: 2 });
    expect(badge()).toBe('BRL · 2 wallets');
    expect(t('dashboard.walletBadge', { count: 1 })).toBe('BRL · 1 wallet');
    setLocale('pt-BR');
    expect(badge()).toBe('BRL · 2 carteiras');
    expect(t('dashboard.walletBadge', { count: 1 })).toBe('BRL · 1 carteira');
  });

  it('leaves a placeholder untouched when its parameter is missing', () => {
    expect(t('common.showSavings')).toContain('{name}');
  });

  it('persists the choice and mirrors it on the document language', () => {
    setLocale('pt-BR');
    expect(window.localStorage.getItem(LOCALE_STORAGE_KEY)).toBe('pt-BR');
    expect(document.documentElement.lang).toBe('pt-BR');
  });
});
