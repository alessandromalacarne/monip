<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { api, ApiError } from '../../lib/api';
  import { clearToken, saveToken } from '../../lib/token';
  import { t } from '../../lib/i18n/locale.svelte';

  let token = $state('');
  let error = $state<string | null>(null);
  let submitting = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    const value = token.trim();
    if (!value) {
      error = t('login.tokenRequired');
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
          ? t('login.invalidToken')
          : err instanceof Error
            ? err.message
            : t('login.validateError');
      return;
    }
    await invalidateAll();
    await goto('/');
  }
</script>

<svelte:head>
  <title>{t('login.title')}</title>
</svelte:head>

<h1>{t('login.heading')}</h1>
<p class="muted">
  {t('login.hintBefore')}
  <code>MONIP_TOKEN</code>
  {t('login.hintAfter')}
</p>

<form onsubmit={submit}>
  <label>
    {t('login.tokenLabel')}
    <input
      type="password"
      autocomplete="current-password"
      bind:value={token}
      disabled={submitting}
      required
    />
  </label>
  <button type="submit" disabled={submitting}>{t('login.submit')}</button>
</form>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}
