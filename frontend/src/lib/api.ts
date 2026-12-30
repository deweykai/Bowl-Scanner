import { session } from './session.svelte'

export interface User {
  id: number
  username: string
  display_name: string
  /** Whether an inventory key is set, which is the same for every user. */
  inventory_enabled: boolean
  is_admin: boolean
  deleted: boolean
}

export interface Package {
  id: number
  /** Assigned by the app, such as PKG0003. */
  reference: string
  /** Entered by the user. */
  reference_number: string
  source: string
  destination: string
  package_date: string
  /** 'closed' is shown to users as "confirmed". */
  status: 'pending' | 'closed'
  created_by: string
  created_by_id: number
  closed_at: string | null
  bowl_count: number
  verified_count: number
}

export interface PackageDetail extends Package {
  /** Photos of the package itself. */
  photos: { id: number }[]
  bowls: Bowl[]
}

export type BowlStatus = 'unchecked' | 'checking' | 'verified' | 'failed'
export type PhotoKind = 'label' | 'extra'

export interface BowlDetails {
  serial: string
  size: string
  note: string
  previous_location: string
  alchemy: string
}

export interface Bowl extends BowlDetails {
  id: number
  package_id: number
  status: BowlStatus
  status_detail: string
  verified_by: string | null
  /** Whether a lookup found the bowl, so its product page can be opened. */
  in_inventory: boolean
  photos: { id: number; kind: PhotoKind }[]
}

/** A bowl entry together with the package it is recorded in. */
export interface BowlListing extends BowlDetails {
  id: number
  status: BowlStatus
  package_id: number
  package_reference: string
  package_date: string
  source: string
  destination: string
}

/** Calls the API. Failures throw an Error whose message can be shown as is. */
async function send(method: string, path: string, body?: unknown): Promise<Response> {
  const init: RequestInit = { method }
  if (body instanceof Blob) {
    init.body = body
  } else if (body !== undefined) {
    init.body = JSON.stringify(body)
    init.headers = { 'Content-Type': 'application/json' }
  }

  let response: Response
  try {
    response = await fetch(`/api${path}`, init)
  } catch {
    throw new Error("Can't reach the server. Check your connection and try again.")
  }
  if (!response.ok) {
    // An expired session sends the user back to the login screen.
    if (response.status === 401) session.user = null
    if (response.status === 413) throw new Error('That photo is too large (25 MB at most).')
    const message = await response.json().then((b) => b.error, () => null)
    throw new Error(message ?? `The server returned an error (${response.status}).`)
  }
  return response
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const response = await send(method, path, body)
  return response.status === 204 ? (undefined as T) : response.json()
}

type NewUser = { username: string; display_name: string; password: string }

export const api = {
  session: () => request<{ setup_required: boolean; user: User | null }>('GET', '/session'),
  setup: (user: NewUser) => request<User>('POST', '/setup', user),
  login: (username: string, password: string) =>
    request<User>('POST', '/login', { username, password }),
  logout: () => request<void>('POST', '/logout'),
  updateMe: (changes: { display_name: string }) =>
    request<User>('PATCH', '/me', changes),
  changePassword: (current_password: string, new_password: string) =>
    request<void>('POST', '/me/password', { current_password, new_password }),
  setInventoryKey: (key: string) => request<void>('PUT', '/inventory-key', { key }),
  removeInventoryKey: () => request<void>('DELETE', '/inventory-key'),
  users: () => request<User[]>('GET', '/users'),
  createUser: (user: NewUser & { is_admin: boolean }) => request<User>('POST', '/users', user),
  updateUser: (
    id: number,
    changes: Partial<Pick<User, 'username' | 'display_name' | 'is_admin'>> & { password?: string },
  ) => request<User>('PATCH', `/users/${id}`, changes),
  deleteUser: (id: number) => request<User>('DELETE', `/users/${id}`),
  restoreUser: (id: number) => request<User>('POST', `/users/${id}/restore`),

  packages: () => request<Package[]>('GET', '/packages'),
  /** An Excel file of the given packages. */
  exportPackages: async (package_ids: number[]) =>
    (await send('POST', '/export', { package_ids })).blob(),
  package: (id: number) => request<PackageDetail>('GET', `/packages/${id}`),
  createPackage: (fields: Pick<Package, 'source' | 'destination' | 'package_date'>) =>
    request<Package>('POST', '/packages', fields),
  updatePackage: (
    id: number,
    changes: Partial<Pick<Package, 'reference_number' | 'source' | 'destination' | 'package_date'>>,
  ) => request<Package>('PATCH', `/packages/${id}`, changes),
  deletePackage: (id: number) => request<void>('DELETE', `/packages/${id}`),
  closePackage: (id: number) => request<Package>('POST', `/packages/${id}/close`),
  reopenPackage: (id: number) => request<Package>('POST', `/packages/${id}/reopen`),

  bowls: () => request<BowlListing[]>('GET', '/bowls'),
  uploadPackagePhoto: (id: number, file: File) =>
    request<{ id: number }[]>('POST', `/packages/${id}/photos`, file),
  deletePackagePhoto: (photoId: number) =>
    request<{ id: number }[]>('DELETE', `/package-photos/${photoId}`),
  createBowl: (packageId: number) => request<Bowl>('POST', `/packages/${packageId}/bowls`),
  updateBowl: (id: number, changes: Partial<BowlDetails>) =>
    request<Bowl>('PATCH', `/bowls/${id}`, changes),
  deleteBowl: (id: number) => request<void>('DELETE', `/bowls/${id}`),
  lookupBowl: (id: number, serial: string) =>
    request<Bowl>('POST', `/bowls/${id}/lookup`, { serial }),
  verifyBowl: (id: number) => request<Bowl>('POST', `/bowls/${id}/verify`),
  uploadPhoto: (bowlId: number, kind: PhotoKind, file: File) =>
    request<Bowl>('POST', `/bowls/${bowlId}/photos?kind=${kind}`, file),
  deletePhoto: (id: number) => request<Bowl>('DELETE', `/photos/${id}`),
}

/** How a bowl is named on screen: [serial] size note alchemy, skipping blanks. */
export const bowlName = (b: BowlDetails) =>
  [`[${b.serial || 'No serial number'}]`, b.size, b.note, b.alchemy].filter(Boolean).join(' ')

export const photoUrl = (id: number) => `/api/photos/${id}`
export const packagePhotoUrl = (id: number) => `/api/package-photos/${id}`

/** Redirects to the bowl's product page in Odoo. */
export const productUrl = (bowlId: number) => `/api/bowls/${bowlId}/product`

export const errorMessage = (e: unknown) => (e instanceof Error ? e.message : String(e))
