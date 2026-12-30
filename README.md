# Bowl Scanner

Tracks which package each bowl was packed in, with photos as evidence.
Svelte frontend, Rust (axum) backend, SQLite database.

## Run

```sh
(cd frontend && npm install && npm run build)
cd backend && cargo run --release
```

Open http://127.0.0.1:3000. The first visit asks you to create the first user, who is an admin.

| Variable | Default | Purpose |
| --- | --- | --- |
| `BOWL_ADDR` | `127.0.0.1:3000` | Address to listen on. Use `0.0.0.0:3000` to reach it from phones on your network. |
| `BOWL_DATA_DIR` | `data` | Holds `bowls.db` and `photos/`. Back up both. |
| `BOWL_STATIC_DIR` | `../frontend/dist` | The built frontend. |
| `BOWL_INVENTORY_URL` | `https://crystal-sedona.odoo.com` | The Odoo server used to look bowls up. |
| `BOWL_SECURE_COOKIES` | `false` | Set to `true` when served over HTTPS. |

Create the first user before opening the app to a network: until then, anyone
who can reach it can. Use an HTTPS reverse proxy on any network you don't trust.

## Run with Docker

```sh
docker build -t bowl-scanner .
docker run -d --name bowl-scanner --restart unless-stopped \
  -p 127.0.0.1:3000:3000 -v bowl-data:/data bowl-scanner
```

Once the first user exists, replace `127.0.0.1:3000:3000` with `3000:3000` to
reach it from other devices. The database and photos live in the `bowl-data`
volume, which outlives the container: to update, build again, then
`docker stop bowl-scanner`, `docker rm bowl-scanner` and repeat the `docker run`.

To bring in data from running without Docker, stop the server and copy it into
a new volume before the first `docker run`:

```sh
docker run --rm -u root -v bowl-data:/data -v "$PWD/backend/data:/from:ro" \
  bowl-scanner sh -c 'cp -r /from/. /data && chown -R bowls /data'
```

## Inventory lookup

An admin sets one Odoo API key for everyone on the Admin page. A lookup finds the
product in the Bowls category whose internal reference is the serial number,
and copies its Size, Note and Alchemy properties and its stock location
(`backend/src/inventory.rs`). It only reads.
Bowls that were found link to their product page, which needs an Odoo login.

Only the server uses the key; it is never sent to a browser. It is stored
unencrypted in `bowls.db`, so protect that file and its backups, and use a
read-only key.

## Develop

Run `cargo run` in `backend` and `npm run dev` in `frontend`; Vite forwards
`/api` to the backend. Checks: `cargo test`, `cargo clippy --all-targets`,
`npm run check`.

## Adding OCR and lookup

Label photos already go through a background check (`backend/src/verify.rs`),
but the check itself is a placeholder that always asks for manual verification.
Implement the `Verifier` trait and pass it to `AppState::open` in `main.rs`.
Filling in blank fields, comparing against what the user typed, timeouts, and
resuming after a restart are handled for you.

Schema changes go in `backend/src/db.rs` as new entries in `MIGRATIONS`.
