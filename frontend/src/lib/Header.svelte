<script lang="ts">
  import type { User } from './api'
  import { follow, route } from './router.svelte'

  let { user, onlogout }: { user: User; onlogout: () => void } = $props()

  let links = $derived([
    ['/', 'Packages'],
    ['/bowls', 'Bowls'],
    ...(user.is_admin ? [['/admin', 'Admin']] : []),
  ])

  // On narrow screens the menu is a dropdown; on wide ones it is always shown.
  let open = $state(false)
  let header: HTMLElement
  let toggle: HTMLButtonElement

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !open) return
    open = false
    toggle.focus()
  }

  /** Closes the menu after a choice from it, or a click elsewhere. */
  function onclick(event: MouseEvent) {
    const target = event.target as Element
    if (!header.contains(target) || target.closest('#menu, .brand')) open = false
  }
</script>

<svelte:window {onkeydown} {onclick} onpopstate={() => (open = false)} />

<header bind:this={header}>
  <a class="brand" href="/" onclick={follow}>Bowl Scanner</a>
  <button
    class="toggle"
    bind:this={toggle}
    aria-expanded={open}
    aria-controls="menu"
    onclick={() => (open = !open)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d={open ? 'M3 3l10 10M13 3L3 13' : 'M2 4h12M2 8h12M2 12h12'} />
    </svg>
    Menu
  </button>
  <div id="menu" class={{ open }}>
    <nav>
      {#each links as [href, name] (href)}
        <a {href} onclick={follow} aria-current={route.path === href ? 'page' : undefined}>{name}</a>
      {/each}
    </nav>
    <a
      class="account"
      href="/account"
      onclick={follow}
      aria-current={route.path === '/account' ? 'page' : undefined}>{user.display_name}</a
    >
    <button onclick={onlogout}>Log out</button>
  </div>
</header>

<style>
  header {
    position: relative;
    display: flex;
    align-items: center;
    gap: 1.5rem;
    padding: 0.5rem 1rem;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }
  .brand {
    color: inherit;
    font-weight: 700;
    text-decoration: none;
    white-space: nowrap;
  }
  #menu {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 1rem;
    min-width: 0;
  }
  nav {
    display: flex;
    gap: 1.25rem;
    margin-right: auto;
  }
  #menu a {
    padding: 0.6rem 0;
    border-bottom: 3px solid transparent;
    overflow-wrap: anywhere;
    text-decoration: none;
  }
  #menu [aria-current] {
    border-color: var(--accent);
    font-weight: 600;
  }
  .toggle {
    display: none;
    gap: 0.5rem;
    margin-left: auto;
  }
  svg {
    width: 1.125rem;
    height: 1.125rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }

  @media (max-width: 36rem) {
    .toggle {
      display: inline-flex;
    }
    #menu {
      position: absolute;
      z-index: 2; /* above the package page's sticky error */
      top: 100%;
      right: 0;
      left: 0;
      display: none;
      padding: 0.5rem 1rem 1rem;
      border-bottom: 1px solid var(--line);
      background: var(--surface);
      box-shadow: 0 0.75rem 1rem rgb(0 0 0 / 0.15);
    }
    #menu.open {
      display: grid;
      gap: 0;
    }
    nav {
      display: grid;
      gap: 0;
      margin: 0;
    }
    #menu a {
      padding: 0.7rem 0.75rem;
      border-bottom: 0;
      border-left: 3px solid transparent;
    }
    #menu .account {
      margin-bottom: 0.5rem;
      border-top: 1px solid var(--line);
    }
    #menu [aria-current] {
      border-left-color: var(--accent);
    }
  }
</style>
