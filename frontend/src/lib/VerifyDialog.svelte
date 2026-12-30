<script lang="ts">
  /** Steers people to an inventory lookup before they verify a bowl by hand. */
  interface Props {
    /** Whether an inventory key is set, so that lookups work. */
    canLookup: boolean
    onlookup: () => void
    onverify: () => void
    onclose: () => void
  }
  let { canLookup, onlookup, onverify, onclose }: Props = $props()

  let dialog: HTMLDialogElement
  $effect(() => dialog.showModal())

  function choose(action: () => void) {
    dialog.close()
    action()
  }
</script>

<dialog bind:this={dialog} {onclose} aria-labelledby="verify-title">
  <div class="stack">
    <h2 id="verify-title">Look it up instead?</h2>
    {#if canLookup}
      <p>Looking the bowl up fills in its details and verifies it for you.</p>
    {:else}
      <p>Lookups would verify the bowl for you, but an admin needs to add the inventory key first.</p>
    {/if}
    <p>
      Only verify by hand if you're certain something is wrong with the inventory, such as this bowl
      being missing from it.
    </p>
    {#if canLookup}
      <button class="yellow" onclick={() => choose(onlookup)}>Look up in inventory</button>
    {/if}
    <button onclick={() => choose(onverify)}>Verify by hand anyway</button>
    <button onclick={() => dialog.close()}>Cancel</button>
  </div>
</dialog>

<style>
  dialog {
    width: min(26rem, 100% - 2rem);
    margin: auto;
    padding: 1.25rem;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.5);
  }
  h2 {
    margin: 0;
  }
</style>
