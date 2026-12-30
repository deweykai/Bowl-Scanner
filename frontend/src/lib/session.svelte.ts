import type { User } from './api'

/** The logged-in user, or null when the login screen should be shown. */
export const session = $state<{ user: User | null }>({ user: null })
