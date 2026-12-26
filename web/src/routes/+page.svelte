<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import { api, ApiError } from '../lib/api';
  import { formatShortDay, isoDate } from '../lib/date';
  import { t } from '../lib/i18n/locale.svelte';
  import { formatCents } from '../lib/money';
  import { clearToken } from '../lib/token';
  import type { AccountWithBalance, Dashboard } from '../lib/types';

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
      error = err instanceof Error ? err.message : t('dashboard.loadError');
    } finally {
      loading = false;
    }
  }

  onMount(load);

  const walletAccounts = $derived(
    dashboard?.accounts.filter((account) => account.kind === 'wallet') ?? [],
  );
  const positiveWallets = $derived(
    walletAccounts.filter((account) => account.balance_cents > 0),
  );
  const positiveTotalCents = $derived(
    positiveWallets.reduce((sum, account) => sum + account.balance_cents, 0),
  );
  const compColors = ['#0f766e', '#14b8a6', '#2dd4bf', '#0d9488', '#5eead4'];
  const otherAccounts = $derived(
    dashboard?.accounts.filter(
      (account) => account.kind === 'external' || account.kind === 'equity',
    ) ?? [],
  );
  const savingsByParent = $derived.by(() => {
    const grouped = new SvelteMap<number, AccountWithBalance[]>();
    for (const account of dashboard?.accounts ?? []) {
      if (account.kind === 'savings' && account.parent_account_id !== null) {
        const siblings = grouped.get(account.parent_account_id) ?? [];
        siblings.push(account);
        grouped.set(account.parent_account_id, siblings);
      }
    }
    return grouped;
  });
  const expandedWalletIds = new SvelteSet<number>();

  function toggleWallet(id: number) {
    if (expandedWalletIds.has(id)) {
      expandedWalletIds.delete(id);
    } else {
      expandedWalletIds.add(id);
    }
  }
  const periodInflowCents = $derived(
    (dashboard?.category_totals ?? [])
      .filter((total) => total.amount_cents > 0)
      .reduce((sum, total) => sum + total.amount_cents, 0),
  );
  const periodOutflowCents = $derived(
    (dashboard?.category_totals ?? [])
      .filter((total) => total.amount_cents < 0)
      .reduce((sum, total) => sum - total.amount_cents, 0),
  );

  const maxCategoryAbsCents = $derived(
    Math.max(
      0,
      ...(dashboard?.category_totals.map((total) =>
        Math.abs(total.amount_cents),
      ) ?? []),
    ),
  );

  function signed(cents: number) {
    return cents > 0 ? `+${formatCents(cents)}` : formatCents(cents);
  }
</script>

<svelte:head>
  <title>{t('dashboard.title')}</title>
</svelte:head>

<h1 class="visually-hidden">{t('nav.dashboard')}</h1>

{#if loading}
  <p>{t('common.loading')}</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else if dashboard}
  <section class="card">
    <div class="page-head">
      <h2 class="stat-label" style="margin:0">
        {t('dashboard.netWorth')}
      </h2>
      <span class="badge b-wallet">
        {t('dashboard.walletBadge', { count: walletAccounts.length })}
      </span>
    </div>
    <p class="net-worth">{formatCents(dashboard.net_worth_cents)}</p>
    <p class="muted">{t('dashboard.allTimeBalance')}</p>
    {#if positiveTotalCents > 0}
      <div class="comp-bar" aria-hidden="true">
        {#each positiveWallets as account, i (account.id)}
          <span
            style="width:{(account.balance_cents / positiveTotalCents) *
              100}%;background:{compColors[i % compColors.length]}"
          ></span>
        {/each}
      </div>
      <ul class="comp-legend">
        {#each positiveWallets as account, i (account.id)}
          <li>
            <span
              class="dot"
              style="background:{compColors[i % compColors.length]}"
            ></span>{account.name}<span class="num">
              {Math.round((account.balance_cents / positiveTotalCents) * 100)}%
            </span>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="flow-head">
      <span class="stat-label" style="margin:0">
        {t('dashboard.periodFlow')}
      </span>
      <span class="muted">{formatShortDay(from)} – {formatShortDay(to)}</span>
    </div>
    <div class="flow-stats">
      <div class="flow-stat">
        <div class="stat-label">{t('dashboard.inflow')}</div>
        <div class="flow-value pos">{signed(periodInflowCents)}</div>
      </div>
      <div class="flow-stat">
        <div class="stat-label">{t('dashboard.outflow')}</div>
        <div class="flow-value">{signed(-periodOutflowCents)}</div>
      </div>
      <div class="flow-stat">
        <div class="stat-label">{t('dashboard.netWalletImpact')}</div>
        <div class="flow-value pos">
          {signed(periodInflowCents - periodOutflowCents)}
        </div>
      </div>
    </div>
  </section>

  <section class="card flush">
    <div class="card-head">
      <h2>{t('dashboard.accountsHeading')}</h2>
      <a href="/accounts">{t('dashboard.manageAccounts')}</a>
    </div>
    {#if dashboard.accounts.length === 0}
      <p class="muted" style="padding:0 26px 18px">
        {t('dashboard.noAccounts')}
      </p>
    {:else}
      <table>
        <thead>
          <tr>
            <th>{t('common.account')}</th><th>{t('common.kind')}</th><th
              class="num"
            >
              {t('dashboard.balance')}
            </th>
          </tr>
        </thead>
        <tbody>
          {#if walletAccounts.length > 0}
            <tr class="group-sep">
              <td colspan="3">{t('dashboard.walletsGroup')}</td>
            </tr>
            {#each walletAccounts as account (account.id)}
              {@const savings = savingsByParent.get(account.id) ?? []}
              {@const expanded = expandedWalletIds.has(account.id)}
              <tr>
                <td>
                  {#if savings.length > 0}
                    <button
                      type="button"
                      class="tree-toggle"
                      aria-expanded={expanded}
                      aria-label={expanded
                        ? t('common.hideSavings', { name: account.name })
                        : t('common.showSavings', { name: account.name })}
                      onclick={() => toggleWallet(account.id)}
                    >
                      <span class="tree-chevron" class:open={expanded}>›</span>
                    </button>
                  {:else}
                    <span class="tree-spacer" aria-hidden="true"></span>
                  {/if}{account.name}{#if savings.length > 0}<span
                      class="tree-count"
                    >
                      {t('common.savingsCount', { count: savings.length })}
                    </span>{/if}
                </td>
                <td>
                  <span class="badge b-wallet">
                    {t(`kind.${account.kind}`)}
                  </span>
                </td>
                <td class="num">{formatCents(account.balance_cents)}</td>
              </tr>
              {#if expanded}
                {#each savings as account (account.id)}
                  <tr class="tree-child">
                    <td>{account.name}</td>
                    <td>
                      <span class="badge b-{account.kind}">
                        {t(`kind.${account.kind}`)}
                      </span>
                    </td>
                    <td class="num">{formatCents(account.balance_cents)}</td>
                  </tr>
                {/each}
              {/if}
            {/each}
          {/if}
          {#if otherAccounts.length > 0}
            <tr class="group-sep">
              <td colspan="3">{t('dashboard.otherGroup')}</td>
            </tr>
            {#each otherAccounts as account (account.id)}
              <tr>
                <td>{account.name}</td>
                <td>
                  <span class="badge b-{account.kind}">
                    {t(`kind.${account.kind}`)}
                  </span>
                </td>
                <td class="num">{formatCents(account.balance_cents)}</td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    {/if}
  </section>

  <section class="card">
    <h2 style="margin-top:0">{t('dashboard.categoryTotals')}</h2>
    <form
      onsubmit={(event) => {
        event.preventDefault();
        load();
      }}
    >
      <label>
        {t('common.from')}
        <input type="date" bind:value={from} required />
      </label>
      <label>
        {t('common.to')}
        <input type="date" bind:value={to} required />
      </label>
      <button type="submit">{t('dashboard.apply')}</button>
    </form>
    <p class="muted">{t('dashboard.walletImpactFor', { from, to })}</p>
    {#if dashboard.category_totals.length === 0}
      <p class="muted">{t('dashboard.noCategoryTotals')}</p>
    {:else}
      <table>
        <thead>
          <tr>
            <th>{t('common.category')}</th><th class="num">
              {t('common.amount')}
            </th>
          </tr>
        </thead>
        <tbody>
          {#each dashboard.category_totals as total (total.category.id)}
            <tr>
              <td>
                {total.category.name}
                {#if maxCategoryAbsCents > 0}
                  <div class="cat-bar" aria-hidden="true">
                    <span
                      style="width:{Math.round(
                        (Math.abs(total.amount_cents) / maxCategoryAbsCents) *
                          100,
                      )}%;background:{total.amount_cents >= 0
                        ? 'var(--accent)'
                        : 'var(--muted)'}"
                    ></span>
                  </div>
                {/if}
              </td>
              <td class="num">{formatCents(total.amount_cents)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>
{/if}
