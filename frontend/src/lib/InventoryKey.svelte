<script lang="ts">
  import { api, errorMessage } from './api'
  import { session } from './session.svelte'

  /** Lets an admin set the inventory key that everyone's lookups use. */
  let key = $state('')
  let busy = $state(false)
  let result = $state({ ok: false, message: '' })
  let saved = $derived(session.user?.inventory_enabled ?? false)

  async function change(action: () => Promise<void>, enabled: boolean, message: string) {
    busy = true
    try {
      await action()
      if (session.user) session.user.inventory_enabled = enabled
      key = ''
      result = { ok: true, message }
    } catch (e) {
      result = { ok: false, message: errorMessage(e) }
    } finally {
      busy = false
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault()
    void change(() => api.setInventoryKey(key), true, 'Key checked and saved.')
  }

  function remove() {
    if (!confirm('Remove the inventory key? Nobody will be able to look bowls up.')) return
    void change(api.removeInventoryKey, false, 'Key removed.')
  }
</script>

<form class="card stack" onsubmit={save}>
  <p class="muted">
    Used for everyone's lookups.
    {saved ? 'A key is saved. Enter another to replace it.' : 'No key is saved yet.'}
  </p>
  <label class="field">
    <span>Key</span>
    <input type="password" bind:value={key} required autocomplete="off" />
  </label>
  {#if result.message}
    <p class={result.ok ? 'muted' : 'error'} role="status">{result.message}</p>
  {/if}
  <button class="primary" disabled={busy}>{busy ? 'Checking…' : 'Save key'}</button>
  {#if saved}
    <button type="button" class="danger" disabled={busy} onclick={remove}>Remove key</button>
  {/if}
</form>
