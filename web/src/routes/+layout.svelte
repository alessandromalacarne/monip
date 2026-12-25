<script lang="ts">
  import '../app.css';
  import { goto, invalidateAll } from '$app/navigation';
  import { page } from '$app/state';
  import { clearToken } from '../lib/token';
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
        Dashboard
      </a>
      <a
        href="/transactions"
        aria-current={page.url.pathname === '/transactions'
          ? 'page'
          : undefined}
      >
        Transactions
      </a>
      {#if data.pluggyEnabled}
        <a
          href="/pluggy"
          aria-current={page.url.pathname === '/pluggy' ? 'page' : undefined}
        >
          Pluggy
        </a>
      {/if}
      <a
        href="/accounts"
        aria-current={page.url.pathname === '/accounts' ? 'page' : undefined}
      >
        Accounts
      </a>
      <a
        href="/categories"
        aria-current={page.url.pathname === '/categories' ? 'page' : undefined}
      >
        Categories
      </a>
    </nav>
    <div class="nav-actions">
      <a
        class="nav-cta"
        href="/operation"
        aria-label="Operation"
        aria-current={page.url.pathname === '/operation' ? 'page' : undefined}
      >
        <span aria-hidden="true">⚡</span> Operation
      </a>
      <button type="button" onclick={logout}>Log out</button>
    </div>
  {/if}
</header>

<main>
  {@render children()}
</main>
