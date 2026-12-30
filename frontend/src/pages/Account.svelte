<script lang="ts">
  import { api, errorMessage, type User } from '../lib/api'
  import Field from '../lib/Field.svelte'
  import { follow } from '../lib/router.svelte'
  import { session } from '../lib/session.svelte'

  let { user }: { user: User } = $props()

  let current = $state('')
  let next = $state('')
  let passwordResult = $state({ ok: false, message: '' })

  async function saveName(display_name: string) {
    session.user = await api.updateMe({ display_name })
  }

  async function changePassword(event: SubmitEvent) {
    event.preventDefault()
    try {
      await api.changePassword(current, next)
      current = next = ''
      passwordResult = { ok: true, message: 'Password changed. Other devices were logged out.' }
    } catch (e) {
      passwordResult = { ok: false, message: errorMessage(e) }
    }
  }
</script>

{#snippet outcome(result: { ok: boolean; message: string })}
  {#if result.message}
    <p class={result.ok ? 'muted' : 'error'} role="status">{result.message}</p>
  {/if}
{/snippet}

<main class="narrow">
  <a href="/" onclick={follow}>← Packages</a>
  <h1>Account</h1>

  <section class="card stack">
    <p class="muted">Logged in as {user.username}</p>
    <Field label="Display name" value={user.display_name} onsave={saveName} />
  </section>

  <h2>Change password</h2>
  <form class="card stack" onsubmit={changePassword}>
    <input type="text" class="visually-hidden" tabindex="-1" aria-hidden="true" autocomplete="username" value={user.username} readonly />
    <label class="field">
      <span>Current password</span>
      <input type="password" bind:value={current} required autocomplete="current-password" />
    </label>
    <label class="field">
      <span>New password (at least 8 characters)</span>
      <input type="password" bind:value={next} required minlength="8" autocomplete="new-password" />
    </label>
    {@render outcome(passwordResult)}
    <button class="primary">Change password</button>
  </form>
</main>
