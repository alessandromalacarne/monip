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
  import { t } from '../../lib/i18n/locale.svelte';
  import type {
    Account,
    PluggyAccount,
    PluggyCredentials,
    SyncPayload,
    SyncReport,
  } from '../../lib/types';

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
      t('pluggy.thisWallet'),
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
        error = err instanceof Error ? err.message : t('pluggy.loadError');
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
      credentialError = t('pluggy.credentialsRequired');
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
          : t('pluggy.validateCredentialsError');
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
          err instanceof Error ? err.message : t('pluggy.syncError');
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
        ? t('pluggy.openingAlreadyPosted')
        : t('pluggy.openingPosted', {
            name: selectedWalletName,
            amount: formatCents(current.wallet_balance_cents + amount),
          });
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : t('pluggy.openingError');
      }
    }
    openingPosting = false;
  }
</script>

<svelte:head>
  <title>{t('pluggy.title')}</title>
</svelte:head>

<div class="page-head">
  <div>
    <h1 style="margin-bottom:4px">{t('pluggy.heading')}</h1>
    <p class="muted" style="margin:0">
      {t('pluggy.subtitle')}
    </p>
  </div>
  {#if credentials}
    <button type="button" class="btn-sm" onclick={changeCredentials}>
      {t('pluggy.changeCredentials')}
    </button>
  {/if}
</div>

{#if loading}
  <p>{t('common.loading')}</p>
{:else if !pluggyEnabled}
  <p>
    {t('pluggy.notEnabledBefore')}
    <code>pluggy</code>
    {t('pluggy.notEnabledAfter')}
  </p>
{:else if !credentials}
  <form class="card stack-form" onsubmit={submitCredentials}>
    <h2>{t('pluggy.credentialsHeading')}</h2>
    <p class="muted">
      {t('pluggy.credentialsHint')}
    </p>
    <label>
      {t('pluggy.clientId')}
      <input bind:value={credentialClientId} autocomplete="off" />
    </label>
    <label>
      {t('pluggy.clientSecret')}
      <input
        type="password"
        bind:value={credentialClientSecret}
        autocomplete="off"
      />
    </label>
    <label>
      {t('pluggy.itemId')}
      <input bind:value={credentialItemId} autocomplete="off" />
    </label>
    <button type="submit" class="btn-primary">
      {t('pluggy.saveCredentials')}
    </button>
    {#if credentialError}
      <p class="error" role="alert" style="margin:0">{credentialError}</p>
    {/if}
  </form>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <div class="pluggy-grid">
    <form class="card sync-form" onsubmit={submit}>
      <h2>{t('pluggy.syncParams')}</h2>
      <label>
        {t('pluggy.accountLabel')}
        <select bind:value={pluggyAccountId}>
          <option value="">{t('pluggy.chooseAccount')}</option>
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
          {t('pluggy.onlyBank')}
        </p>
      {/if}
      <label>
        {t('pluggy.walletLabel')}
        <select bind:value={walletAccountId}>
          <option value="">{t('common.chooseWallet')}</option>
          {#each wallets as account (account.id)}
            <option value={String(account.id)}>{account.name}</option>
          {/each}
        </select>
      </label>
      {#if wallets.length === 0}
        <p class="muted">
          {t('pluggy.noWalletsBefore')}
          <a href="/accounts">{t('common.accountsPage')}</a>
          {t('pluggy.noWalletsAfter')}
        </p>
      {/if}
      <div class="date-row">
        <label>
          {t('pluggy.fromOptional')}
          <input type="date" bind:value={dateFrom} />
        </label>
        <label>
          {t('pluggy.toOptional')}
          <input type="date" bind:value={dateTo} />
        </label>
      </div>
      <p class="muted">{t('pluggy.leaveDatesBlank')}</p>
      <button class="btn-primary" type="submit" disabled={!canSync || syncing}>
        {syncing ? t('pluggy.syncing') : t('pluggy.syncNow')}
      </button>
    </form>

    <div class="pluggy-side">
      {#if actionError}
        <p class="error" role="alert" style="margin:0">{actionError}</p>
      {/if}

      {#if pluggyAccounts.length === 0}
        <p class="muted" style="margin:0">
          {t('pluggy.noAccountsFound')}
        </p>
      {/if}

      {#if !report}
        <div class="card" style="margin:0">
          <p class="muted" style="margin:0">
            {t('pluggy.emptyReport')}
          </p>
        </div>
      {/if}

      {#if report}
        <h2>{t('pluggy.report')}</h2>
        <div class="flow-stats">
          <div class="flow-stat">
            <div class="stat-label">{t('pluggy.created')}</div>
            <div class="flow-value pos">{report.created}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">{t('pluggy.duplicates')}</div>
            <div class="flow-value">{report.duplicates}</div>
          </div>
          <div class="flow-stat stat-skipped">
            <div class="stat-label">{t('pluggy.skippedPending')}</div>
            <div class="flow-value">{report.skipped_pending}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">{t('pluggy.skippedNoCounterparty')}</div>
            <div class="flow-value">{report.skipped_no_counterparty}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">{t('pluggy.skippedUnsupported')}</div>
            <div class="flow-value">{report.skipped_unsupported}</div>
          </div>
          <div class="flow-stat">
            <div class="stat-label">{t('pluggy.skippedNameCollision')}</div>
            <div class="flow-value">{report.skipped_name_collision}</div>
          </div>
        </div>
        {#if report.pluggy_balance_cents !== null && report.implied_opening_cents !== null}
          <div class="card" style="margin-top:20px">
            <h3 style="margin-top:0">{t('pluggy.balanceCheck')}</h3>
            <p>
              {t('pluggy.pluggySaysBefore')}
              <strong>
                {formatCents(report.pluggy_balance_cents)}
              </strong>
              {t('pluggy.pluggySaysAfter')}
            </p>
            <p>
              {t('pluggy.monipShowsBefore')}
              <strong>
                {formatCents(report.wallet_balance_cents)}
              </strong>
              {t('pluggy.monipShowsAfter', { name: selectedWalletName })}
            </p>
            {#if report.implied_opening_cents === 0}
              <p>{t('pluggy.theyMatch')}</p>
              {#if openingMessage}
                <p>{openingMessage}</p>
              {/if}
            {:else}
              <p>
                {t('pluggy.differenceBefore')}
                <strong>
                  {formatCents(report.implied_opening_cents)}
                </strong>
                {t('pluggy.differenceAfter', {
                  pluggy: formatCents(report.pluggy_balance_cents),
                  wallet: formatCents(report.wallet_balance_cents),
                })}
              </p>
              <p class="muted">
                {t('pluggy.openingExplain', {
                  amount: formatCents(report.implied_opening_cents),
                  negAmount: formatCents(-report.implied_opening_cents),
                  name: selectedWalletName,
                })}
              </p>
              <p class="muted">
                {t('pluggy.openingSavingsNote')}
              </p>
              {#if totalSkipped > 0}
                <p class="muted">
                  {t('pluggy.skippedNote', { count: totalSkipped })}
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
                    ? t('pluggy.posting')
                    : t('pluggy.postOpening', {
                        amount: formatCents(report.implied_opening_cents),
                      })}
                </button>
              {/if}
            {/if}
          </div>
        {:else}
          <div class="card" style="margin-top:20px">
            <h3 style="margin-top:0">{t('pluggy.balanceCheck')}</h3>
            <p class="muted">
              {t('pluggy.balanceUnknown')}
            </p>
          </div>
        {/if}
        {#if report.name_collisions.length > 0}
          <div class="warning-card" style="margin-top:20px">
            <h3 style="margin-top:0">{t('pluggy.nameCollisions')}</h3>
            <p class="muted">
              {t('pluggy.collisionsHintBefore')}
              <a href="/accounts">{t('common.accountsPage')}</a>
              {t('pluggy.collisionsHintAfter')}
            </p>
            <ul>
              {#each report.name_collisions as collision (collision.account_id)}
                <li>
                  {t('pluggy.collisionLine', {
                    name: collision.name,
                    kind: t(`kind.${collision.kind}`),
                    id: collision.account_id,
                  })}
                </li>
              {/each}
            </ul>
          </div>
        {/if}
        {#if report.skipped.length > 0}
          <h3>{t('pluggy.skippedTransactions')}</h3>
          <div class="card flush">
            <table>
              <thead>
                <tr>
                  <th>{t('common.date')}</th>
                  <th>{t('common.description')}</th>
                  <th>{t('pluggy.counterparty')}</th>
                  <th>{t('common.amount')}</th>
                  <th>{t('pluggy.reason')}</th>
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
                        <span class="badge b-danger">
                          {t('pluggy.reason.pending')}
                        </span>
                      {:else}
                        {t(`pluggy.reason.${entry.reason}`)}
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
