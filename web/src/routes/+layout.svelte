<script lang="ts">
  import '../app.css';
  import { goto, invalidateAll } from '$app/navigation';
  import { page } from '$app/state';
  import { clearToken } from '../lib/token';
  import {
    getLocale,
    setLocale,
    SUPPORTED_LOCALES,
    t,
  } from '../lib/i18n/locale.svelte';
  import type { Locale } from '../lib/i18n/locale.svelte';
  import type { Snippet } from 'svelte';

  let {
    children,
    data,
  }: { children: Snippet; data: { pluggyEnabled: boolean } } = $props();

  const isLogin = $derived(page.url.pathname === '/login');

  async function logout() {
    clearToken();
    await invalidateAll();
    await goto('/login');
  }
</script>

<header>
  <a class="brand" href="/" aria-label="monip">
    <span class="logo-badge" aria-hidden="true">m</span>
    <span>monip</span>
  </a>
  {#if !isLogin}
    <nav>
      <a href="/" aria-current={page.url.pathname === '/' ? 'page' : undefined}>
        {t('nav.dashboard')}
      </a>
      <a
        href="/transactions"
        aria-current={page.url.pathname === '/transactions'
          ? 'page'
          : undefined}
      >
        {t('nav.transactions')}
      </a>
      {#if data.pluggyEnabled}
        <a
          href="/pluggy"
          aria-current={page.url.pathname === '/pluggy' ? 'page' : undefined}
        >
          {t('nav.pluggy')}
        </a>
      {/if}
      <a
        href="/accounts"
        aria-current={page.url.pathname === '/accounts' ? 'page' : undefined}
      >
        {t('nav.accounts')}
      </a>
      <a
        href="/categories"
        aria-current={page.url.pathname === '/categories' ? 'page' : undefined}
      >
        {t('nav.categories')}
      </a>
    </nav>
  {/if}
  <div class="nav-actions">
    <select
      aria-label={t('common.language')}
      value={getLocale()}
      onchange={(event) => setLocale(event.currentTarget.value as Locale)}
    >
      {#each SUPPORTED_LOCALES as locale (locale)}
        <option value={locale}>
          {locale === 'en' ? 'English' : 'Português (BR)'}
        </option>
      {/each}
    </select>
    {#if !isLogin}
      <a
        class="nav-cta"
        href="/operation"
        aria-label={t('nav.operation')}
        aria-current={page.url.pathname === '/operation' ? 'page' : undefined}
      >
        <span aria-hidden="true">⚡</span>
        {t('nav.operation')}
      </a>
      <button type="button" onclick={logout}>{t('nav.logout')}</button>
    {/if}
  </div>
</header>

<main>
  {@render children()}
</main>
