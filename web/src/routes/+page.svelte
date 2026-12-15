<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { api, ApiError } from '../lib/api';
  import { isoDate } from '../lib/date';
  import { formatCents } from '../lib/money';
  import { clearToken } from '../lib/token';
  import type { Dashboard } from '../lib/types';

  const now = new Date();
  const initialFrom = isoDate(new Date(now.getFullYear(), now.getMonth(), 1));
  const initialTo = isoDate(new Date(now.getFullYear(), now.getMonth() + 1, 0));

  let from = $state(initialFrom);
  let to = $state(initialTo);
  let dashboard = $state<Dashboard | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);

  async function load() {
    loading = true;
    error = null;
    try {
      dashboard = await api.getDashboard(from, to);
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        clearToken();
        await invalidateAll();
        await goto('/login');
        return;
      }
      error = err instanceof Error ? err.message : 'Could not load dashboard';
    } finally {
      loading = false;
    }
  }

  onMount(load);
</script>

<svelte:head>
  <title>Monip — dashboard</title>
</svelte:head>

<h1>Dashboard</h1>

{#if loading}
  <p>Loading…</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else if dashboard}
  <section class="card">
    <h2>Net worth</h2>
    <p class="net-worth">{formatCents(dashboard.net_worth_cents)}</p>
    <p class="muted">Wallet accounts only, all-time.</p>
  </section>

  <h2>Accounts</h2>
  {#if dashboard.accounts.length === 0}
    <p class="muted">No accounts yet.</p>
  {:else}
    <table>
      <thead>
        <tr><th>Account</th><th>Kind</th><th class="num">Balance</th></tr>
      </thead>
      <tbody>
        {#each dashboard.accounts as account (account.id)}
          <tr>
            <td>{account.name}</td>
            <td>{account.kind}</td>
            <td class="num">{formatCents(account.balance_cents)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  <h2>Category totals</h2>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      load();
    }}
  >
    <label>
      From
      <input type="date" bind:value={from} required />
    </label>
    <label>
      To
      <input type="date" bind:value={to} required />
    </label>
    <button type="submit">Apply</button>
  </form>
  <p class="muted">Wallet impact for {from} to {to}.</p>
  {#if dashboard.category_totals.length === 0}
    <p class="muted">No category totals for this period.</p>
  {:else}
    <table>
      <thead>
        <tr><th>Category</th><th class="num">Amount</th></tr>
      </thead>
      <tbody>
        {#each dashboard.category_totals as total (total.category.id)}
          <tr>
            <td>{total.category.name}</td>
            <td class="num">{formatCents(total.amount_cents)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}
