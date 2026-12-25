<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import {
    clearPluggyCredentials,
    loadPluggyCredentials,
    savePluggyCredentials,
  } from '../../lib/pluggy-credentials';
  import { formatCents } from '../../lib/money';
  import type {
    Account,
    PluggyAccount,
    PluggyCredentials,
    SkippedReason,
    SyncPayload,
    SyncReport,
  } from '../../lib/types';

  const skippedReasonLabels: Record<SkippedReason, string> = {
    pending: 'Pending',
    unknown_status: 'Unknown status',
    unsupported_amount: 'Unsupported amount',
    invalid_date: 'Invalid date',
    no_counterparty: 'No counterparty',
    name_collision: 'Name collision',
    sign_mismatch: 'Sign mismatch',
  };

  let accounts = $state<Account[]>([]);
  let pluggyAccounts = $state<PluggyAccount[]>([]);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);
  let credentialError = $state<string | null>(null);
  let pluggyEnabled = $state(false);
  let credentials = $state<PluggyCredentials | null>(null);
  let credentialClientId = $state('');
  let credentialClientSecret = $state('');
  let credentialItemId = $state('');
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
      const features = await api.getFeatures();
      pluggyEnabled = features.pluggy;
      if (!pluggyEnabled) {
        return;
      }
      credentials = loadPluggyCredentials();
      if (!credentials) {
        accounts = await api.listAccounts();
        return;
      }
      [accounts, pluggyAccounts] = await Promise.all([
        api.listAccounts(),
        api.listPluggyAccounts(credentials),
      ]);
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        error =
          err instanceof Error ? err.message : 'Could not load Pluggy accounts';
      }
    } finally {
      loading = false;
    }
  }

  async function submitCredentials(event: SubmitEvent) {
    event.preventDefault();
    const entered: PluggyCredentials = {
      client_id: credentialClientId.trim(),
      client_secret: credentialClientSecret.trim(),
      item_id: credentialItemId.trim(),
    };
    if (!entered.client_id || !entered.client_secret || !entered.item_id) {
      credentialError = 'All three Pluggy credential fields are required.';
      return;
    }
    credentialError = null;
    try {
      // Validate against Pluggy before persisting: rejected credentials
      // stay only in the form fields, never in browser storage.
      await api.listPluggyAccounts(entered);
    } catch (err) {
      if (await handleUnauthorized(err)) {
        return;
      }
      credentialError =
        err instanceof Error
          ? err.message
          : 'Could not validate Pluggy credentials';
      return;
    }
    savePluggyCredentials(entered);
    credentials = entered;
    await loadAll();
  }

  function changeCredentials() {
    if (credentials) {
      credentialClientId = credentials.client_id;
      credentialItemId = credentials.item_id;
    }
    credentialClientSecret = '';
    credentialError = null;
    clearPluggyCredentials();
    credentials = null;
    pluggyAccounts = [];
  }

  onMount(loadAll);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!canSync || !credentials) return;
    syncing = true;
    actionError = null;
    report = null;

    const payload: SyncPayload = {
      credentials,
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
{:else if !pluggyEnabled}
  <p>
    Pluggy is not enabled on this server. This build was compiled without the
    <code>pluggy</code> feature.
  </p>
{:else if !credentials}
  <form onsubmit={submitCredentials}>
    <h2>Pluggy credentials</h2>
    <p class="muted">
      Your Pluggy credentials stay in this browser and are sent with each
      request; the server does not store them.
    </p>
    <label>
      Client ID
      <input bind:value={credentialClientId} autocomplete="off" />
    </label>
    <label>
      Client secret
      <input
        type="password"
        bind:value={credentialClientSecret}
        autocomplete="off"
      />
    </label>
    <label>
      Item ID
      <input bind:value={credentialItemId} autocomplete="off" />
    </label>
    <button type="submit">Save credentials</button>
  </form>
  {#if credentialError}
    <p class="error" role="alert">{credentialError}</p>
  {/if}
{:else if error}
  <p class="error" role="alert">{error}</p>
  <p class="muted">
    <button type="button" onclick={changeCredentials}>
      Change credentials
    </button>
  </p>
{:else}
  <p class="muted">
    Using saved Pluggy credentials.
    <button type="button" onclick={changeCredentials}>
      Change credentials
    </button>
  </p>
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
    {#if report.skipped.length > 0}
      <h3>Skipped transactions</h3>
      <table>
        <thead>
          <tr>
            <th>Date</th>
            <th>Description</th>
            <th>Counterparty</th>
            <th>Amount</th>
            <th>Reason</th>
          </tr>
        </thead>
        <tbody>
          {#each report.skipped as entry (entry.pluggy_id)}
            <tr>
              <td>{entry.date.slice(0, 10)}</td>
              <td>{entry.description}</td>
              <td>{entry.counterparty ?? '—'}</td>
              <td>
                {entry.amount_cents === null
                  ? '—'
                  : formatCents(entry.amount_cents)}
              </td>
              <td>{skippedReasonLabels[entry.reason]}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {/if}
{/if}
