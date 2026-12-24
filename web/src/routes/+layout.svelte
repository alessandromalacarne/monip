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
  <a class="brand" href="/">Monip</a>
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
      <a
        href="/operation"
        aria-current={page.url.pathname === '/operation' ? 'page' : undefined}
      >
        Operation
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
      <button type="button" onclick={logout}>Log out</button>
    </nav>
  {/if}
</header>

<main>
  {@render children()}
</main>
