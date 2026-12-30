<script lang="ts">
  import type { BowlStatus } from './api'

  let { status }: { status: BowlStatus | 'uploading' } = $props()

  const marks = {
    unchecked: ['', 'Not checked'],
    uploading: ['…', 'Uploading'],
    checking: ['…', 'Checking'],
    verified: ['✓', 'Verified'],
    failed: ['!', 'Needs attention'],
  }
</script>

<span class="status {status}">
  <span class="mark" aria-hidden="true">{marks[status][0]}</span>
  {marks[status][1]}
</span>

<style>
  .status {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.875rem;
    white-space: nowrap;
  }
  .mark {
    display: grid;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: 50%;
    border: 2px solid var(--muted);
    font-weight: 700;
    line-height: 1;
  }
  .uploading .mark,
  .checking .mark {
    background: var(--yellow);
    border-color: var(--yellow);
    color: var(--on-yellow);
  }
  .verified .mark {
    background: var(--verified);
    border-color: var(--verified);
    color: #fff;
  }
  .failed .mark {
    background: #c62828;
    border-color: #c62828;
    color: #fff;
  }
</style>
