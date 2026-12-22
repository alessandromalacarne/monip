<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { api, ApiError } from '../../lib/api';
  import { clearToken, saveToken } from '../../lib/token';

  let token = $state('');
  let error = $state<string | null>(null);
  let submitting = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    const value = token.trim();
    if (!value) {
      error = 'Token is required';
      return;
    }
    submitting = true;
    saveToken(value);
    try {
      await api.getDashboard();
    } catch (err) {
      clearToken();
      submitting = false;
      error =
        err instanceof ApiError && err.status === 401
          ? 'Invalid token'
          : err instanceof Error
            ? err.message
            : 'Could not validate token';
      return;
    }
    await invalidateAll();
    await goto('/');
  }
</script>

<svelte:head>
  <title>Monip — enter token</title>
</svelte:head>

<h1>Enter token</h1>
<p class="muted">
  Paste the <code>MONIP_TOKEN</code> configured on the server. It is stored only in
  this browser.
</p>

<form onsubmit={submit}>
  <label>
    Token
    <input
      type="password"
      autocomplete="current-password"
      bind:value={token}
      disabled={submitting}
      required
    />
  </label>
  <button type="submit" disabled={submitting}>Log in</button>
</form>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}
