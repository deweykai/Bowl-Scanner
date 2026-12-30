export const route = $state({ path: location.pathname })

window.addEventListener('popstate', () => (route.path = location.pathname))

export function navigate(path: string) {
  history.pushState({ from: location.pathname }, '', path)
  route.path = location.pathname
  window.scrollTo(0, 0)
}

/** The page that linked to this one, if any. Survives a reload. */
export const cameFrom = (): string | undefined => history.state?.from

/** Click handler for links within the app; leaves new-tab clicks alone. */
export function follow(event: MouseEvent & { currentTarget: HTMLAnchorElement }) {
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return
  event.preventDefault()
  navigate(event.currentTarget.pathname + event.currentTarget.hash)
}
