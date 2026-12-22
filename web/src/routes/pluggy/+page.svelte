<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import type {
    Account,
    PluggyAccount,
    SyncPayload,
    SyncReport,
  } from '../../lib/types';

  let accounts = $state<Account[]>([]);
  let pluggyAccounts = $state<PluggyAccount[]>([]);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);
  let notConfigured = $state(false);
  let loading = $state(true);
  let pluggyAccountId = $state('');
  let walletAccountId = $state('');
  let dateFrom = $state('');
  let dateTo = $state('');
  let syncing = $state(false);
  let report = $state<SyncReport | null>(null);

  const wallets = $derived(
    accounts.filter((account) => account.kind === 'wallet'),
  );
  const selectedPluggyAccount = $derived(
    pluggyAccounts.find((account) => account.id === pluggyAccountId),
  );
  const canSync = $derived(
    selectedPluggyAccount?.type === 'BANK' &&
      selectedPluggyAccount.currencyCode === 'BRL' &&
      walletAccountId !== '',
  );

  async function handleUnauthorized(err: unknown): Promise<boolean> {
    if (err instanceof ApiError && err.status === 401) {
      clearToken();
      await invalidateAll();
      await goto('/login');
      return true;
    }
    return false;
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      [accounts, pluggyAccounts] = await Promise.all([
        api.listAccounts(),
        api.listPluggyAccounts(),
      ]);
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        // Loading Pluggy accounts only answers 422 when no
        // MONIP_PLUGGY_* variables are set on the server.
        if (err instanceof ApiError && err.status === 422) {
          notConfigured = true;
        } else {
          error =
            err instanceof Error
              ? err.message
              : 'Could not load Pluggy accounts';
        }
      }
    } finally {
      loading = false;
    }
  }

  onMount(loadAll);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!canSync) return;
    syncing = true;
    actionError = null;
    report = null;

    const payload: SyncPayload = {
      wallet_account_id: Number(walletAccountId),
      pluggy_account_id: pluggyAccountId,
    };
    if (dateFrom) payload.date_from = dateFrom;
    if (dateTo) payload.date_to = dateTo;

    try {
      report = await api.syncPluggy(payload);
    } catch (err) {
      syncing = false;
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not sync transactions';
      }
      return;
    }
    syncing = false;
  }
</script>

<svelte:head>
  <title>Monip — pluggy</title>
</svelte:head>

<h1>Pluggy</h1>

{#if loading}
  <p>Loading…</p>
{:else if notConfigured}
  <p>
    Pluggy is not configured on this server. Set <code>
      MONIP_PLUGGY_CLIENT_ID
    </code>,
    <code>MONIP_PLUGGY_CLIENT_SECRET</code> and
    <code>MONIP_PLUGGY_ITEM_ID</code>, then restart Monip to enable bank sync.
  </p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <form onsubmit={submit}>
    <h2>Sync bank transactions</h2>
    <label>
      Pluggy account
      <select bind:value={pluggyAccountId}>
        <option value="">Choose a Pluggy account…</option>
        {#each pluggyAccounts as account (account.id)}
          <option value={account.id}>
            {account.name} ({account.type}{account.subtype
              ? ` · ${account.subtype}`
              : ''} ·
            {account.currencyCode ?? '?'})
          </option>
        {/each}
      </select>
    </label>
    {#if selectedPluggyAccount && !canSync}
      <p class="muted">
        Only BANK accounts in BRL can be synced; other accounts are listed but
        not imported.
      </p>
    {/if}
    <label>
      Monip wallet
      <select bind:value={walletAccountId}>
        <option value="">Choose a wallet…</option>
        {#each wallets as account (account.id)}
          <option value={String(account.id)}>{account.name}</option>
        {/each}
      </select>
    </label>
    {#if wallets.length === 0}
      <p class="muted">
        No wallet accounts yet. Add one on the <a href="/accounts">
          Accounts page
        </a> first.
      </p>
    {/if}
    <label>
      From (optional)
      <input type="date" bind:value={dateFrom} />
    </label>
    <label>
      To (optional)
      <input type="date" bind:value={dateTo} />
    </label>
    <p class="muted">Leave the dates blank to sync the last 90 days.</p>
    <button type="submit" disabled={!canSync || syncing}>
      {syncing ? 'Syncing…' : 'Sync transactions'}
    </button>
  </form>

  {#if actionError}
    <p class="error" role="alert">{actionError}</p>
  {/if}

  {#if pluggyAccounts.length === 0}
    <p class="muted">No Pluggy accounts found for the configured connection.</p>
  {/if}

  {#if report}
    <h2>Sync report</h2>
    <table>
      <tbody>
        <tr><th>Created</th><td>{report.created}</td></tr>
        <tr><th>Duplicates</th><td>{report.duplicates}</td></tr>
        <tr><th>Skipped (pending)</th><td>{report.skipped_pending}</td></tr>
        <tr>
          <th>Skipped (no counterparty)</th><td>
            {report.skipped_no_counterparty}
          </td>
        </tr>
        <tr>
          <th>Skipped (unsupported)</th><td>{report.skipped_unsupported}</td>
        </tr>
        <tr>
          <th>Skipped (name collision)</th><td>
            {report.skipped_name_collision}
          </td>
        </tr>
      </tbody>
    </table>
    {#if report.name_collisions.length > 0}
      <h3>Name collisions</h3>
      <p class="muted">
        These counterparties already exist as a non-external account, so their
        transactions were skipped. Rename one of them on the <a
          href="/accounts"
        >
          Accounts page
        </a> and sync again.
      </p>
      <ul>
        {#each report.name_collisions as collision (collision.account_id)}
          <li>
            {collision.name} — {collision.kind} account #{collision.account_id}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
{/if}
