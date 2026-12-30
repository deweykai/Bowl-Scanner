<script lang="ts">
  import { api, errorMessage } from '../lib/api'
  import { session } from '../lib/session.svelte'

  /** Logs in, or on first run creates the first user. */
  let { setup, onsetup }: { setup: boolean; onsetup: () => void } = $props()

  let username = $state('')
  let displayName = $state('')
  let password = $state('')
  let error = $state('')
  let busy = $state(false)

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    busy = true
    error = ''
    try {
      session.user = setup
        ? await api.setup({ username, display_name: displayName, password })
        : await api.login(username, password)
      if (setup) onsetup()
    } catch (e) {
      error = errorMessage(e)
    } finally {
      busy = false
    }
  }
</script>

<main class="narrow">
  <h1>{setup ? 'Create the first user' : 'Log in'}</h1>
  {#if setup}
    <p class="muted">Bowl Scanner has no users yet. This one will be an admin, who can add more.</p>
  {/if}
  <form class="card stack" onsubmit={submit}>
    <label class="field">
      <span>Username</span>
      <input bind:value={username} required autocomplete="username" autocapitalize="none" />
    </label>
    {#if setup}
      <label class="field">
        <span>Display name</span>
        <input bind:value={displayName} required autocomplete="name" />
      </label>
    {/if}
    <label class="field">
      <span>Password{setup ? ' (at least 8 characters)' : ''}</span>
      <input
        type="password"
        bind:value={password}
        required
        minlength={setup ? 8 : undefined}
        autocomplete={setup ? 'new-password' : 'current-password'}
      />
    </label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <button class="primary" disabled={busy}>{setup ? 'Create user' : 'Log in'}</button>
  </form>
</main>
