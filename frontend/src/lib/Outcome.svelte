<script lang="ts">
  /** Says whether an action worked. Shows nothing while the message is blank. */
  let { result }: { result: { ok: boolean; message: string } } = $props()
</script>

{#if result.message}
  <p class={result.ok ? 'success' : 'error'} role="status">
    {#if result.ok}<span aria-hidden="true">✓</span>{/if}
    {result.message}
  </p>
{/if}
