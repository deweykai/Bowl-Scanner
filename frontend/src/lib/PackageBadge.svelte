<script lang="ts">
  import type { Package } from './api'

  let { status }: { status: Package['status'] } = $props()
</script>

<span class={['badge', { confirmed: status === 'closed' }]}>
  {#if status === 'closed'}<span aria-hidden="true">✓</span> Confirmed{:else}Pending{/if}
</span>

<style>
  .badge {
    display: inline-block;
    padding: 0.1rem 0.6rem;
    border: 1px solid var(--yellow);
    border-radius: 1rem;
    background: var(--yellow);
    color: var(--on-yellow);
    font-size: 0.875rem;
    white-space: nowrap;
  }
  .confirmed {
    border-color: var(--verified);
    background: var(--verified);
    color: #fff;
  }
</style>
