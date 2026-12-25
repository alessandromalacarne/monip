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
  let openingPosting = $state(false);
  let openingMessage = $state<string | null>(null);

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
  const selectedWalletName = $derived(
    wallets.find((account) => account.id === Number(walletAccountId))?.name ??
      'this wallet',
  );
  const totalSkipped = $derived(
    report
      ? report.skipped_pending +
          report.skipped_no_counterparty +
          report.skipped_unsupported +
          report.skipped_name_collision
      : 0,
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
    openingMessage = null;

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

  // Posts exactly the difference shown in the balance check — the
  // amount printed on the button — never a silently recomputed number.
  async function postOpeningBalance() {
    const current = report;
    if (!current || !current.implied_opening_cents) return;
    const amount = current.implied_opening_cents;
    openingPosting = true;
    openingMessage = null;
    try {
      const result = await api.postPluggyOpeningBalance({
        wallet_account_id: Number(walletAccountId),
        pluggy_account_id: pluggyAccountId,
        amount_cents: amount,
      });
      if (report === current) {
        report = {
          ...current,
          wallet_balance_cents: result.already_posted
            ? current.wallet_balance_cents
            : current.wallet_balance_cents + amount,
          implied_opening_cents: result.already_posted
            ? current.implied_opening_cents
            : 0,
        };
      }
      openingMessage = result.already_posted
        ? 'This opening balance was already posted earlier, so nothing was created again. Run the sync again to verify the difference.'
        : `Opening balance posted. “${selectedWalletName}” is now ${formatCents(current.wallet_balance_cents + amount)} in Monip. Run the sync again to verify the difference is zero.`;
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not post opening balance';
      }
    }
    openingPosting = false;
  }
</script>

<svelte:head>
  <title>Monip — pluggy</title>
</svelte:head>

<div class="page-head">
  <div>
    <h1 style="margin-bottom:4px">Pluggy Bank Sync</h1>
    <p class="muted" style="margin:0">
      Credentials stay strictly in this browser. Only BANK accounts in BRL sync.
    </p>
  </div>
  {#if credentials}
    <button type="button" class="btn-sm" onclick={changeCredentials}>
      Change credentials
    </button>
  {/if}
</div>

{#if loading}
  <p>Loading…</p>
{:else if !pluggyEnabled}
  <p>
    Pluggy is not enabled on this server. This build was compiled without the
    <code>pluggy</code> feature.
  </p>
{:else if !credentials}
  <form class="card stack-form" onsubmit={submitCredentials}>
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
    <button type="submit" class="btn-primary">Save credentials</button>
    {#if credentialError}
      <p class="error" role="alert" style="margin:0">{credentialError}</p>
    {/if}
  </form>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <div class="pluggy-grid">
    <form class="card sync-form" onsubmit={submit}>
      <h2>Sync parameters</h2>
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
      <div class="date-row">
        <label>
          From (optional)
          <input type="date" bind:value={dateFrom} />
        </label>
        <label>
          To (optional)
          <input type="date" bind:value={dateTo} />
        </label>
      </div>
      <p class="muted">Leave the dates blank to sync the last 90 days.</p>
      <button class="btn-primary" type="submit" disabled={!canSync || syncing}>
        {syncing ? 'Syncing…' : 'Sync transactions'}
      </button>
    </form>

    <div class="pluggy-side">
      {#if actionError}
        <p class="error" role="alert" style="margin:0">{actionError}</p>
      {/if}

      {#if pluggyAccounts.length === 0}
        <p class="muted" style="margin:0">
          No Pluggy accounts found for the configured connection.
        </p>
      {/if}

      {#if !report}
        <div class="card" style="margin:0">
          <p class="muted" style="margin:0">
            Run a sync to see created, duplicates and skipped transactions here.
          </p>
        </div>
      {/if}

      {#if report}
        <h2>Sync report</h2>
        <div class="flow-stats">
          <div class="flow-stat">
            <div class="stat-label">Created</div>
            <div class="flow-value pos">{report.created}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">Duplicates</div>
            <div class="flow-value">{report.duplicates}</div>
          </div>
          <div class="flow-stat stat-skipped">
            <div class="stat-label">Skipped (pending)</div>
            <div class="flow-value">{report.skipped_pending}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">Skipped (no counterparty)</div>
            <div class="flow-value">{report.skipped_no_counterparty}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">Skipped (unsupported)</div>
            <div class="flow-value">{report.skipped_unsupported}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">Skipped (name collision)</div>
            <div class="flow-value">{report.skipped_name_collision}</div>
          </div>
        </div>
        {#if report.pluggy_balance_cents !== null && report.implied_opening_cents !== null}
          <div class="card" style="margin-top:20px">
            <h3 style="margin-top:0">Balance check against Pluggy</h3>
            <p>
              Pluggy says this account has <strong>
                {formatCents(report.pluggy_balance_cents)}
              </strong> (read when this sync started).
            </p>
            <p>
              Monip shows <strong>
                {formatCents(report.wallet_balance_cents)}
              </strong>
              for “{selectedWalletName}”, counting only the transactions
              imported so far.
            </p>
            {#if report.implied_opening_cents === 0}
              <p>They match. Nothing to post.</p>
              {#if openingMessage}
                <p>{openingMessage}</p>
              {/if}
            {:else}
              <p>
                The difference is <strong>
                  {formatCents(report.implied_opening_cents)}
                </strong>
                ({formatCents(report.pluggy_balance_cents)} − {formatCents(
                  report.wallet_balance_cents,
                )}). That difference is the balance from before the first
                imported transaction.
              </p>
              <p class="muted">
                Monip will not post this by itself. If you press the button
                below, Monip creates exactly one transaction: {formatCents(
                  report.implied_opening_cents,
                )} to “{selectedWalletName}” and {formatCents(
                  -report.implied_opening_cents,
                )} to the equity account “Opening balance”, dated the day before your
                earliest imported transaction. You can delete it later like any other
                transaction. Pressing it again creates nothing.
              </p>
              <p class="muted">
                This only covers the wallet itself. Money reserved in savings
                buckets inside it has its own separate opening balances, which
                Pluggy does not report — those stay as they are.
              </p>
              {#if totalSkipped > 0}
                <p class="muted">
                  Note: this sync skipped {totalSkipped}
                  {totalSkipped === 1 ? 'transaction' : 'transactions'}. A
                  missing transaction would be counted inside the difference
                  above, so only post if those skips are expected — otherwise
                  sync again first.
                </p>
              {/if}
              {#if openingMessage}
                <p>{openingMessage}</p>
              {:else}
                <button
                  type="button"
                  class="btn-primary"
                  disabled={openingPosting}
                  onclick={postOpeningBalance}
                >
                  {openingPosting
                    ? 'Posting…'
                    : `Post opening balance of ${formatCents(report.implied_opening_cents)}`}
                </button>
              {/if}
            {/if}
          </div>
        {:else}
          <div class="card" style="margin-top:20px">
            <h3 style="margin-top:0">Balance check against Pluggy</h3>
            <p class="muted">
              Pluggy did not report a balance for this account, so Monip cannot
              check whether the wallet matches.
            </p>
          </div>
        {/if}
        {#if report.name_collisions.length > 0}
          <div class="warning-card" style="margin-top:20px">
            <h3 style="margin-top:0">Name collisions</h3>
            <p class="muted">
              These counterparties already exist as a non-external account, so
              their transactions were skipped. Rename one of them on the <a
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
          </div>
        {/if}
        {#if report.skipped.length > 0}
          <h3>Skipped transactions</h3>
          <div class="card flush">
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
                    <td>
                      {#if entry.reason === 'pending'}
                        <span class="badge b-danger">Pending</span>
                      {:else}
                        {skippedReasonLabels[entry.reason]}
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .page-head {
    margin-top: 22px;
    margin-bottom: 22px;
  }

  .page-head h1 {
    margin-top: 0;
  }

  form.card h2 {
    margin-top: 0;
  }

  .stack-form {
    flex-direction: column;
    align-items: stretch;
    box-sizing: border-box;
    max-width: 480px;
  }

  .stack-form h2,
  .stack-form p {
    margin: 0;
  }

  .pluggy-grid {
    display: grid;
    align-items: start;
    gap: 20px;
  }

  @media (min-width: 1024px) {
    .pluggy-grid {
      grid-template-columns: 360px 1fr;
    }
  }

  .sync-form {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
    box-sizing: border-box;
    min-width: 0;
    margin-top: 0;
  }

  .sync-form > label {
    flex: none;
    min-width: 0;
  }

  .sync-form select,
  .sync-form input {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
  }

  .date-row > label {
    min-width: 0;
  }

  .date-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .pluggy-side {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 14px;
  }

  .pluggy-side .flow-stats {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    margin: 0;
  }

  .pluggy-side .flow-value {
    font-size: 1.75rem;
  }

  .stat-skipped {
    border-color: #fecaca;
    background: #fef2f2;
  }

  .stat-skipped .stat-label {
    color: #991b1b;
  }

  .stat-skipped .flow-value {
    color: #dc2626;
  }

  @media (prefers-color-scheme: dark) {
    .stat-skipped {
      border-color: #5b2126;
      background: #2a1215;
    }

    .stat-skipped .stat-label {
      color: #ff8a80;
    }

    .stat-skipped .flow-value {
      color: #ff8a80;
    }
  }
</style>
