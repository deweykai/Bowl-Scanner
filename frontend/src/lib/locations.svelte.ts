/** Locations that new packages start with. A convenience remembered by this
 *  browser only, so losing it (or storage being blocked) does no harm. */
const KEY = 'new-package-locations'

function load(): { source: string; destination: string } {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? '{}')
    return { source: String(saved.source ?? ''), destination: String(saved.destination ?? '') }
  } catch {
    return { source: '', destination: '' }
  }
}

export const locations = $state(load())

export function rememberLocations() {
  try {
    localStorage.setItem(KEY, JSON.stringify(locations))
  } catch {
    // Still usable until the page is reloaded.
  }
}
