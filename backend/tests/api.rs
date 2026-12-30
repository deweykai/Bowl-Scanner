use std::{path::PathBuf, sync::Arc, time::Duration};

use async_trait::async_trait;
use axum::{
    Json, Router,
    body::Body,
    extract::Path,
    http::{HeaderMap, Method, Request, StatusCode, header},
    routing::post,
};
use bowl_scanner::{
    AppState, router,
    verify::{Details, NotConfigured, Verifier},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

/// Stands in for Odoo, answering for one bowl and one valid key.
async fn fake_odoo() -> String {
    async fn search(
        Path(model): Path<String>,
        headers: HeaderMap,
        Json(query): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        if headers[header::AUTHORIZATION] != "Bearer good-key" {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"name": "Unauthorized"})),
            );
        }
        let first = &query["domain"][0];
        let found = match model.as_str() {
            "stock.quant" => json!([{"id": 1, "location_id": [9, "Studio / Bay 05 / Shelf 5"]}]),
            _ if first[0] == "default_code" && first[2] == "broken" => {
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
            }
            _ if first[0] == "default_code" && first[2] == "partial" => {
                json!([{"id": 8, "product_properties": [{"string": "Size", "value": "7\""}]}])
            }
            _ if first[0] == "default_code" && first[2] != "100176" => json!([]),
            _ => json!([{"id": 7, "product_properties": [
                {"name": "a1", "type": "separator", "string": "Bowl Info"},
                {"name": "a2", "type": "char", "string": "Size", "value": "6\""},
                {"name": "a3", "type": "char", "string": "Note", "value": "E+5"},
                {"name": "a4", "type": "char", "string": "Alchemy", "value": "MORGANITE"},
                {"name": "a5", "type": "monetary", "string": "Retail $", "value": 12.5},
            ]}]),
        };
        (StatusCode::OK, Json(found))
    }
    let router = Router::new().route("/json/2/{model}/search_read", post(search));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

struct App {
    router: Router,
    cookie: String,
    dir: TempDir,
}

impl App {
    fn new(verifier: impl Verifier) -> Self {
        Self::with_inventory(verifier, "http://127.0.0.1:1")
    }

    fn with_inventory(verifier: impl Verifier, inventory_url: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(dir.path(), Arc::new(verifier), inventory_url, false).unwrap();
        Self {
            router: router(state, dir.path()),
            cookie: String::new(),
            dir,
        }
    }

    /// An app with a logged-in user.
    async fn ready(verifier: impl Verifier) -> Self {
        Self::new(verifier).set_up().await
    }

    async fn set_up(self) -> Self {
        let mut app = self;
        let new = json!({"username": "ana", "display_name": "Ana", "password": "password1"});
        assert_eq!(app.send("POST", "/api/setup", new).await.0, 200);
        app
    }

    async fn raw(&mut self, method: &str, uri: &str, body: Vec<u8>) -> (StatusCode, Vec<u8>) {
        let request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).unwrap())
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookie)
            .body(Body::from(body))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        if let Some(cookie) = response.headers().get(header::SET_COOKIE) {
            let cookie = cookie.to_str().unwrap();
            assert!(cookie.contains("HttpOnly") || cookie.contains("Max-Age=0"));
            self.cookie = cookie.split(';').next().unwrap().to_owned();
        }
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }

    async fn send(&mut self, method: &str, uri: &str, body: Value) -> (u16, Value) {
        let (status, bytes) = self.raw(method, uri, body.to_string().into_bytes()).await;
        (
            status.as_u16(),
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&mut self, uri: &str) -> Value {
        let (status, body) = self.send("GET", uri, Value::Null).await;
        assert_eq!(status, 200, "GET {uri}: {body}");
        body
    }

    async fn new_package(&mut self) -> Value {
        let new = json!({"package_date": "2026-01-31", "source": " Studio ", "destination": ""});
        let (status, package) = self.send("POST", "/api/packages", new).await;
        assert_eq!(status, 201, "{package}");
        package
    }

    async fn new_bowl(&mut self, package: i64) -> i64 {
        let uri = format!("/api/packages/{package}/bowls");
        let (status, bowl) = self.send("POST", &uri, Value::Null).await;
        assert_eq!(status, 201, "{bowl}");
        bowl["id"].as_i64().unwrap()
    }

    async fn upload(&mut self, bowl: i64, kind: &str) -> Value {
        let uri = format!("/api/bowls/{bowl}/photos?kind={kind}");
        let (status, body) = self.raw("POST", &uri, JPEG.to_vec()).await;
        assert_eq!(status, 201);
        serde_json::from_slice(&body).unwrap()
    }

    /// The package's first bowl, once no longer being checked.
    async fn settled(&mut self, package: i64) -> Value {
        for _ in 0..200 {
            let bowl = self.get(&format!("/api/packages/{package}")).await["bowls"][0].clone();
            if bowl["status"] != "checking" {
                return bowl;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("bowl stayed in checking");
    }

    fn photo_files(&self) -> usize {
        std::fs::read_dir(self.dir.path().join("photos"))
            .unwrap()
            .count()
    }
}

/// Finds the same details for every label.
struct Finds(Details);

#[async_trait]
impl Verifier for Finds {
    async fn check(&self, label: PathBuf) -> Result<Details, String> {
        assert_eq!(std::fs::read(label).unwrap(), JPEG);
        Ok(self.0.clone())
    }
}

fn found() -> Finds {
    Finds(Details {
        serial: "SN1".into(),
        size: "8 in".into(),
        ..Details::default()
    })
}

#[tokio::test]
async fn first_run_setup_happens_once() {
    let mut app = App::new(NotConfigured);
    assert_eq!(app.get("/api/session").await["setup_required"], true);
    assert_eq!(app.send("GET", "/api/packages", Value::Null).await.0, 401);

    let short = json!({"username": "ana", "display_name": "", "password": "short"});
    assert_eq!(app.send("POST", "/api/setup", short).await.0, 400);
    let new = json!({"username": "ana", "display_name": "", "password": "password1"});
    assert_eq!(app.send("POST", "/api/setup", new.clone()).await.0, 200);
    assert_eq!(app.send("POST", "/api/setup", new).await.0, 409);

    let session = app.get("/api/session").await;
    assert_eq!(session["setup_required"], false);
    assert_eq!(session["user"]["display_name"], "ana");
}

#[tokio::test]
async fn login_logout_and_password_change() {
    let mut app = App::ready(NotConfigured).await;
    let first_session = app.cookie.clone();

    let bad = json!({"username": "ana", "password": "wrong password"});
    assert_eq!(app.send("POST", "/api/login", bad).await.0, 401);
    let good = json!({"username": "ANA", "password": "password1"});
    assert_eq!(app.send("POST", "/api/login", good.clone()).await.0, 200);

    let wrong = json!({"current_password": "nope", "new_password": "password2"});
    assert_eq!(app.send("POST", "/api/me/password", wrong).await.0, 400);
    let right = json!({"current_password": "password1", "new_password": "password2"});
    assert_eq!(app.send("POST", "/api/me/password", right).await.0, 204);

    // This session survives; the other one does not.
    app.get("/api/users").await;
    let current = std::mem::replace(&mut app.cookie, first_session);
    assert_eq!(app.send("GET", "/api/users", Value::Null).await.0, 401);

    app.cookie = current.clone();
    assert_eq!(app.send("POST", "/api/logout", Value::Null).await.0, 204);
    app.cookie = current;
    assert_eq!(app.send("GET", "/api/users", Value::Null).await.0, 401);
    assert_eq!(app.send("POST", "/api/login", good).await.0, 401);
}

#[tokio::test]
async fn references_are_shared_between_users() {
    let mut app = App::ready(NotConfigured).await;
    let package = app.new_package().await;
    assert_eq!(package["reference"], "PKG0001");
    assert_eq!(package["source"], "Studio");

    let ben = json!({"username": "ben", "display_name": "Ben", "password": "password1"});
    assert_eq!(app.send("POST", "/api/users", ben.clone()).await.0, 201);
    assert_eq!(app.send("POST", "/api/users", ben.clone()).await.0, 409);
    assert_eq!(app.send("POST", "/api/login", ben).await.0, 200);

    let mut new = json!({"package_date": "2026-01-31", "source": " ", "destination": "Gallery"});
    let (status, _) = app.send("POST", "/api/packages", new.clone()).await;
    assert_eq!(status, 400, "blank source");
    new["source"] = json!("Shop");
    let (_, package) = app.send("POST", "/api/packages", new).await;
    assert_eq!(package["reference"], "PKG0002");
    assert_eq!(package["source"], "Shop");
    assert_eq!(package["destination"], "Gallery");
}

#[tokio::test]
async fn package_closes_only_when_every_bowl_is_verified() {
    let mut app = App::ready(NotConfigured).await;
    app.new_package().await;
    let close = "/api/packages/1/close";
    let destination = json!({"destination": "Shop"});
    assert_eq!(
        app.send("PATCH", "/api/packages/1", destination.clone())
            .await
            .0,
        200
    );
    assert_eq!(
        app.send("POST", close, Value::Null).await.0,
        409,
        "no bowls"
    );

    let bowl = app.new_bowl(1).await;
    let (bowl_uri, verify) = (
        format!("/api/bowls/{bowl}"),
        format!("/api/bowls/{bowl}/verify"),
    );
    assert_eq!(
        app.send("POST", close, Value::Null).await.0,
        409,
        "unchecked bowl"
    );

    assert_eq!(app.upload(bowl, "label").await["status"], "checking");
    assert_eq!(app.settled(1).await["status"], "failed");
    assert_eq!(
        app.send("POST", close, Value::Null).await.0,
        409,
        "failed bowl"
    );

    assert_eq!(
        app.send("POST", &verify, Value::Null).await.0,
        409,
        "no serial"
    );
    app.send("PATCH", &bowl_uri, json!({"serial": " SN1 "}))
        .await;
    let (_, verified) = app.send("POST", &verify, Value::Null).await;
    assert_eq!(verified["status"], "verified");
    assert_eq!(verified["serial"], "SN1");
    assert_eq!(verified["verified_by"], "Ana");

    // Edits undo verification.
    let (_, edited) = app.send("PATCH", &bowl_uri, json!({"size": "9"})).await;
    assert_eq!(edited["status"], "failed");
    assert_eq!(
        app.send("POST", close, Value::Null).await.0,
        409,
        "edited bowl"
    );
    app.send("POST", &verify, Value::Null).await;

    assert_eq!(app.send("POST", close, Value::Null).await.0, 200);

    // Closed packages are read-only.
    assert_eq!(
        app.send("PATCH", "/api/packages/1", destination).await.0,
        409
    );
    assert_eq!(
        app.send("PATCH", &bowl_uri, json!({"size": "1"})).await.0,
        409
    );
    assert_eq!(app.send("DELETE", &bowl_uri, Value::Null).await.0, 409);
    assert_eq!(
        app.send("POST", "/api/packages/1/bowls", Value::Null)
            .await
            .0,
        409
    );
    let photo = format!("{bowl_uri}/photos?kind=extra");
    assert_eq!(app.raw("POST", &photo, JPEG.to_vec()).await.0, 409);
    assert_eq!(app.photo_files(), 1);

    // Reopening makes it editable again and keeps its bowls verified.
    let reopen = "/api/packages/1/reopen";
    let (status, package) = app.send("POST", reopen, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(package["status"], "pending");
    assert_eq!(package["closed_at"], Value::Null);
    assert_eq!(package["verified_count"], 1);
    assert_eq!(
        app.send("PATCH", &bowl_uri, json!({"size": "1"})).await.0,
        200
    );
    let missing = "/api/packages/99/reopen";
    assert_eq!(app.send("POST", missing, Value::Null).await.0, 404);
}

#[tokio::test]
async fn only_pending_packages_can_be_deleted() {
    let mut app = App::ready(found()).await;
    for package in [1, 2] {
        app.new_package().await;
        let bowl = app.new_bowl(package).await;
        app.upload(bowl, "label").await;
        app.upload(bowl, "extra").await;
        assert_eq!(app.settled(package).await["status"], "verified");
    }
    assert_eq!(app.photo_files(), 4);

    let destination = json!({"destination": "Shop"});
    app.send("PATCH", "/api/packages/2", destination).await;
    let close = "/api/packages/2/close";
    assert_eq!(app.send("POST", close, Value::Null).await.0, 200);
    let delete = async |app: &mut App, id| {
        let uri = format!("/api/packages/{id}");
        app.send("DELETE", &uri, Value::Null).await.0
    };
    assert_eq!(delete(&mut app, 2).await, 409, "confirmed");
    assert_eq!(app.photo_files(), 4);

    // Deleting takes that package's bowls and photos, and nothing else's.
    assert_eq!(delete(&mut app, 1).await, 204);
    assert_eq!(delete(&mut app, 1).await, 404);
    assert_eq!(app.photo_files(), 2);
    let bowls = app.get("/api/bowls").await;
    assert_eq!(bowls.as_array().unwrap().len(), 1);
    assert_eq!(bowls[0]["package_id"], 2);

    // Once reopened it can go too, and its number is not reused.
    app.send("POST", "/api/packages/2/reopen", Value::Null)
        .await;
    assert_eq!(delete(&mut app, 2).await, 204);
    assert_eq!(app.photo_files(), 0);
    assert_eq!(app.new_package().await["reference"], "PKG0003");
}

#[tokio::test]
async fn serials_repeat_across_packages_but_not_within_one() {
    let mut app = App::ready(NotConfigured).await;
    app.new_package().await;
    app.new_package().await;
    let serial = json!({"serial": "SN1"});
    for (package, expected) in [(1, 200), (2, 200), (1, 409)] {
        let bowl = app.new_bowl(package).await;
        let uri = format!("/api/bowls/{bowl}");
        assert_eq!(app.send("PATCH", &uri, serial.clone()).await.0, expected);
    }

    // The list of all bowls has one entry per package, newest first.
    let bowls = app.get("/api/bowls").await;
    assert_eq!(bowls.as_array().unwrap().len(), 3);
    assert_eq!(bowls[1]["serial"], "SN1");
    assert_eq!(bowls[1]["package_reference"], "PKG0002");
    assert_eq!(bowls[1]["source"], "Studio");
    assert_eq!(bowls[1]["status"], "unchecked");
    assert_eq!(bowls[2]["serial"], "SN1");
    assert_eq!(bowls[2]["package_id"], 1);
}

#[tokio::test]
async fn photos_are_stored_replaced_and_cleaned_up() {
    let mut app = App::ready(NotConfigured).await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;

    let uri = format!("/api/bowls/{bowl}/photos?kind=extra");
    let html = b"<script>".to_vec();
    assert_eq!(app.raw("POST", &uri, html).await.0, 400);

    app.upload(bowl, "label").await;
    app.upload(bowl, "extra").await;
    let photos = app.upload(bowl, "label").await["photos"].clone();
    assert_eq!(photos.as_array().unwrap().len(), 2, "label was replaced");
    assert_eq!(app.photo_files(), 2);

    let photo = |i: usize| format!("/api/photos/{}", photos[i]["id"]);
    assert_eq!(photos[0]["kind"], "extra");
    let (status, bytes) = app.raw("GET", &photo(0), vec![]).await;
    assert_eq!((status.as_u16(), bytes.as_slice()), (200, JPEG));

    assert_eq!(
        app.send("DELETE", &photo(1), Value::Null).await.0,
        409,
        "label"
    );
    assert_eq!(app.send("DELETE", &photo(0), Value::Null).await.0, 200);
    assert_eq!(app.photo_files(), 1);

    let uri = format!("/api/bowls/{bowl}");
    assert_eq!(app.send("DELETE", &uri, Value::Null).await.0, 204);
    assert_eq!(app.photo_files(), 0);
}

#[tokio::test]
async fn successful_check_fills_blanks_and_verifies() {
    let mut app = App::ready(found()).await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;
    app.upload(bowl, "label").await;
    let bowl = app.settled(1).await;
    assert_eq!(bowl["status"], "verified");
    assert_eq!(bowl["serial"], "SN1");
    assert_eq!(bowl["size"], "8 in");
    assert_eq!(bowl["verified_by"], Value::Null);
}

#[tokio::test]
async fn check_fails_when_it_disagrees_with_the_user() {
    let mut app = App::ready(found()).await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;
    let uri = format!("/api/bowls/{bowl}");
    app.send("PATCH", &uri, json!({"serial": "SN2"})).await;
    app.upload(bowl, "label").await;
    let bowl = app.settled(1).await;
    assert_eq!(bowl["status"], "failed");
    assert_eq!(bowl["serial"], "SN2", "what the user typed is kept");
    assert_eq!(bowl["size"], "8 in");
    assert!(bowl["status_detail"].as_str().unwrap().contains("SN1"));
}

#[tokio::test]
async fn crashing_check_fails_the_bowl() {
    struct Crashes;
    #[async_trait]
    impl Verifier for Crashes {
        async fn check(&self, _: PathBuf) -> Result<Details, String> {
            panic!("expected by this test")
        }
    }
    let mut app = App::ready(Crashes).await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;
    app.upload(bowl, "label").await;
    assert_eq!(app.settled(1).await["status"], "failed");
}

#[tokio::test]
async fn inventory_lookup_fills_in_and_verifies() {
    let app = App::with_inventory(NotConfigured, &fake_odoo().await);
    let mut app = app.set_up().await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;
    let (uri, lookup) = (
        format!("/api/bowls/{bowl}"),
        format!("/api/bowls/{bowl}/lookup"),
    );
    let entered = json!({"serial": "100176", "size": "9\"", "alchemy": "RUBBER"});
    app.send("PATCH", &uri, entered).await;
    let serial = json!({"serial": "100176"});

    // A working key is needed, and is never sent back.
    assert_eq!(app.send("POST", &lookup, serial.clone()).await.0, 400);
    let key = "/api/inventory-key";
    assert_eq!(app.send("PUT", key, json!({"key": "bad-key"})).await.0, 400);
    assert_eq!(
        app.get("/api/session").await["user"]["inventory_enabled"],
        false
    );
    let good = json!({"key": " good-key "});
    assert_eq!(app.send("PUT", key, good.clone()).await.0, 204);

    // It works for everyone, but only admins can change it.
    let ben = json!({"username": "ben", "display_name": "Ben", "password": "password1"});
    app.send("POST", "/api/users", ben.clone()).await;
    let ana = app.cookie.clone();
    let (_, user) = app.send("POST", "/api/login", ben).await;
    assert_eq!(user["inventory_enabled"], true);
    assert_eq!(app.send("PUT", key, good).await.0, 403);
    assert_eq!(app.send("DELETE", key, Value::Null).await.0, 403);
    app.new_package().await;
    let own = app.new_bowl(2).await;
    app.send("PATCH", &format!("/api/bowls/{own}"), serial.clone())
        .await;
    let own = format!("/api/bowls/{own}/lookup");
    let (_, found) = app.send("POST", &own, serial.clone()).await;
    assert_eq!(found["status"], "verified");
    app.cookie = ana.clone();

    // Before a lookup there is no product page to open.
    let product = format!("/api/bowls/{bowl}/product");
    assert_eq!(app.raw("GET", &product, vec![]).await.0, 404);

    // The inventory replaces what was typed.
    let (status, found) = app.send("POST", &lookup, serial.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(found["status"], "verified");
    assert_eq!(found["size"], "6\"");
    assert_eq!(found["note"], "E+5");
    assert_eq!(found["alchemy"], "MORGANITE");
    assert_eq!(found["previous_location"], "Studio / Bay 05 / Shelf 5");

    // The product page can be opened, and still can after other edits.
    assert_eq!(found["in_inventory"], true);
    app.send("PATCH", &uri, json!({"note": "E+6"})).await;
    let request = Request::get(&product)
        .header(header::COOKIE, &app.cookie)
        .body(Body::empty())
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 303);
    let location = response.headers()[header::LOCATION].to_str().unwrap();
    assert!(location.ends_with("/odoo/product.product/7"), "{location}");
    app.send("POST", &lookup, serial.clone()).await;

    // A serial that was never saved is refused, leaving the bowl alone.
    let unsaved = json!({"serial": "999"});
    assert_eq!(app.send("POST", &lookup, unsaved.clone()).await.0, 409);
    let (_, renamed) = app.send("PATCH", &uri, unsaved.clone()).await;
    assert_eq!(renamed["in_inventory"], false, "now a different bowl");
    let (_, missing) = app.send("POST", &lookup, unsaved).await;
    assert_eq!(missing["status"], "failed");
    assert!(missing["status_detail"].as_str().unwrap().contains("999"));

    // Details the inventory lacks are kept, but not vouched for.
    let partial = json!({"serial": "partial"});
    app.send("PATCH", &uri, partial.clone()).await;
    let (_, found) = app.send("POST", &lookup, partial).await;
    assert_eq!(found["status"], "failed");
    assert_eq!(found["size"], "7\"");
    assert_eq!(found["note"], "E+5");
    let detail = found["status_detail"].as_str().unwrap();
    assert!(detail.contains("no note, alchemy for"), "{detail}");

    // Trouble reaching the inventory says nothing about the bowl.
    let broken = json!({"serial": "broken"});
    app.send("PATCH", &uri, broken.clone()).await;
    assert_eq!(app.send("POST", &lookup, broken).await.0, 502);
    let bowl = app.settled(1).await;
    assert!(bowl["status_detail"].as_str().unwrap().contains("no note"));

    // No response contains the key.
    app.cookie = ana;
    for uri in [
        "/api/session",
        "/api/users",
        "/api/packages/1",
        "/api/bowls",
    ] {
        assert!(
            !app.get(uri).await.to_string().contains("good-key"),
            "{uri}"
        );
    }
    assert_eq!(app.send("DELETE", key, Value::Null).await.0, 204);
    assert_eq!(
        app.get("/api/session").await["user"]["inventory_enabled"],
        false
    );
}

#[tokio::test]
async fn export_has_a_row_per_bowl_with_photos() {
    use calamine::Reader;

    let mut app = App::ready(NotConfigured).await;
    for _ in 0..3 {
        app.new_package().await;
    }
    let update = json!({"destination": "Shop", "reference_number": " PO-7 "});
    let (_, package) = app.send("PATCH", "/api/packages/1", update).await;
    assert_eq!(package["reference_number"], "PO-7");
    for serial in ["007", "=1+1"] {
        let bowl = app.new_bowl(1).await;
        let details = json!({"serial": serial, "size": "7\"", "note": "F", "alchemy": "RUBBER"});
        app.send("PATCH", &format!("/api/bowls/{bowl}"), details)
            .await;
    }
    // A real photo and an unreadable one for the first bowl.
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(1200, 900)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let photos = "/api/bowls/1/photos?kind=";
    let label = app
        .raw("POST", &format!("{photos}label"), png.into_inner())
        .await;
    assert_eq!(label.0, 201);
    app.upload(1, "extra").await;

    // Package 3 is not asked for; package 2 has no bowls but still gets a row.
    let request = json!({"package_ids": [1, 2]}).to_string().into_bytes();
    let (status, file) = app.raw("POST", "/api/export", request).await;
    assert_eq!(status, 200);
    let mut book = calamine::Xlsx::new(std::io::Cursor::new(file)).unwrap();
    let sheet = book.worksheet_range("Bowls").unwrap();
    let rows: Vec<Vec<String>> = sheet
        .rows()
        .map(|r| r.iter().map(ToString::to_string).collect())
        .collect();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0][..3], ["Label photo", "Serial number", "Bowl"]);
    assert_eq!(rows[1][3], "PKG0002");
    let first = [
        "",
        "007",
        "[007] 7\" F RUBBER",
        "PKG0001",
        "PO-7",
        "F",
        "RUBBER",
        "7\"",
    ];
    assert_eq!(rows[2][..8], first);
    assert_eq!(rows[2][8..], ["Studio", "Shop", "Photo could not be read"]);
    assert_eq!(rows[3][1], "=1+1", "typed text is not a formula");
}

#[tokio::test]
async fn admins_manage_users() {
    let mut app = App::ready(NotConfigured).await;
    assert_eq!(app.get("/api/session").await["user"]["is_admin"], true);
    let ana = app.cookie.clone();
    let ben = json!({"username": "ben", "display_name": "Ben", "password": "password1"});
    let (status, user) = app.send("POST", "/api/users", ben.clone()).await;
    assert_eq!((status, &user["is_admin"]), (201, &json!(false)));

    // Ben, who is not an admin, can do none of it.
    assert_eq!(app.send("POST", "/api/login", ben.clone()).await.0, 200);
    let ben_cookie = app.cookie.clone();
    app.new_package().await;
    let promote = json!({"is_admin": true});
    for (method, uri) in [
        ("GET", "/api/users"),
        ("POST", "/api/users"),
        ("PATCH", "/api/users/2"),
        ("DELETE", "/api/users/1"),
        ("POST", "/api/users/1/restore"),
    ] {
        let body = if uri == "/api/users" {
            ben.clone()
        } else {
            promote.clone()
        };
        assert_eq!(app.send(method, uri, body).await.0, 403, "{method} {uri}");
    }

    // Ana can edit him. A new password logs him out.
    app.cookie = ana.clone();
    let changes = json!({"username": "benny", "display_name": "Benny", "password": "password2"});
    let (status, user) = app.send("PATCH", "/api/users/2", changes).await;
    assert_eq!((status, &user["username"]), (200, &json!("benny")));
    app.cookie = ben_cookie;
    assert_eq!(app.send("GET", "/api/packages", Value::Null).await.0, 401);
    let benny = json!({"username": "benny", "password": "password2"});
    assert_eq!(app.send("POST", "/api/login", benny.clone()).await.0, 200);
    let ben_cookie = std::mem::replace(&mut app.cookie, ana.clone());

    // She cannot lock everyone out of user management.
    let demote = json!({"is_admin": false});
    assert_eq!(
        app.send("PATCH", "/api/users/1", demote.clone()).await.0,
        409
    );
    assert_eq!(app.send("DELETE", "/api/users/1", Value::Null).await.0, 409);
    let password = json!({"password": "password9"});
    assert_eq!(app.send("PATCH", "/api/users/1", password).await.0, 409);

    // Deleting ends his access but keeps his name on his package.
    let (status, user) = app.send("DELETE", "/api/users/2", Value::Null).await;
    assert_eq!((status, &user["deleted"]), (200, &json!(true)));
    let package = app.get("/api/packages/1").await;
    assert_eq!(package["created_by"], "Benny");
    assert_eq!(package["created_by_id"], 2);
    let taken = json!({"username": "Benny", "display_name": "", "password": "password1"});
    let (status, error) = app.send("POST", "/api/users", taken).await;
    assert_eq!(status, 409);
    assert!(error["error"].as_str().unwrap().contains("Restore"));
    app.cookie = ben_cookie;
    assert_eq!(app.send("GET", "/api/packages", Value::Null).await.0, 401);
    assert_eq!(app.send("POST", "/api/login", benny.clone()).await.0, 401);

    // Restored and promoted, he can demote Ana.
    app.cookie = ana.clone();
    assert_eq!(
        app.send("POST", "/api/users/2/restore", Value::Null)
            .await
            .0,
        200
    );
    assert_eq!(app.send("PATCH", "/api/users/2", promote).await.0, 200);
    assert_eq!(app.send("POST", "/api/login", benny).await.0, 200);
    assert_eq!(app.send("PATCH", "/api/users/1", demote).await.0, 200);
    app.cookie = ana;
    assert_eq!(app.send("GET", "/api/users", Value::Null).await.0, 403);
}

#[tokio::test]
async fn only_the_owner_or_an_admin_can_change_a_package() {
    let mut app = App::ready(NotConfigured).await;
    let ana = app.cookie.clone();
    for name in ["ben", "cat"] {
        let user = json!({"username": name, "display_name": name, "password": "password1"});
        app.send("POST", "/api/users", user).await;
    }
    let login = |name: &str| json!({"username": name, "password": "password1"});

    // Ben makes a package with everything in it.
    app.send("POST", "/api/login", login("ben")).await;
    app.new_package().await;
    let bowl = app.new_bowl(1).await;
    let serial = json!({"serial": "SN1"});
    app.send("PATCH", &format!("/api/bowls/{bowl}"), serial.clone())
        .await;
    app.upload(bowl, "extra").await;
    app.upload(bowl, "label").await;
    app.settled(1).await;

    // Cat can see all of it and change none of it.
    app.send("POST", "/api/login", login("cat")).await;
    let before = app.get("/api/packages/1").await;
    assert_eq!(app.get("/api/packages").await.as_array().unwrap().len(), 1);
    assert_eq!(app.get("/api/bowls").await.as_array().unwrap().len(), 1);
    assert_eq!(app.raw("GET", "/api/photos/1", vec![]).await.0, 200);
    let export = json!({"package_ids": [1]}).to_string().into_bytes();
    assert_eq!(app.raw("POST", "/api/export", export).await.0, 200);
    for (method, uri, body) in [
        ("PATCH", "/api/packages/1", json!({"source": "X"})),
        ("DELETE", "/api/packages/1", Value::Null),
        ("POST", "/api/packages/1/close", Value::Null),
        ("POST", "/api/packages/1/reopen", Value::Null),
        ("POST", "/api/packages/1/bowls", Value::Null),
        ("PATCH", "/api/bowls/1", json!({"serial": "X"})),
        ("DELETE", "/api/bowls/1", Value::Null),
        ("POST", "/api/bowls/1/verify", Value::Null),
        ("POST", "/api/bowls/1/lookup", serial),
        ("DELETE", "/api/photos/1", Value::Null),
    ] {
        assert_eq!(app.send(method, uri, body).await.0, 403, "{method} {uri}");
    }
    let photo = "/api/bowls/1/photos?kind=extra";
    assert_eq!(app.raw("POST", photo, JPEG.to_vec()).await.0, 403);
    assert_eq!(app.get("/api/packages/1").await, before);
    assert_eq!(app.photo_files(), 2);

    // Ana, an admin, can change it.
    app.cookie = ana;
    let update = json!({"destination": "Shop"});
    assert_eq!(app.send("PATCH", "/api/packages/1", update).await.0, 200);
    assert_eq!(
        app.send("POST", "/api/bowls/1/verify", Value::Null).await.0,
        200
    );
    assert_eq!(
        app.send("POST", "/api/packages/1/close", Value::Null)
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn packages_have_photos_of_their_own() {
    let mut app = App::ready(NotConfigured).await;
    app.new_package().await;
    let uri = "/api/packages/1/photos";
    let html = b"<script>".to_vec();
    assert_eq!(app.raw("POST", uri, html).await.0, 400);
    for _ in 0..2 {
        assert_eq!(app.raw("POST", uri, JPEG.to_vec()).await.0, 201);
    }
    let bowl = app.new_bowl(1).await;
    app.upload(bowl, "extra").await;
    let package = app.get("/api/packages/1").await;
    assert_eq!(package["photos"], json!([{"id": 1}, {"id": 2}]));
    assert_eq!(package["bowls"][0]["photos"].as_array().unwrap().len(), 1);

    // Others can look but not touch.
    let ana = app.cookie.clone();
    let ben = json!({"username": "ben", "display_name": "Ben", "password": "password1"});
    app.send("POST", "/api/users", ben.clone()).await;
    app.send("POST", "/api/login", ben).await;
    let photo = "/api/package-photos/1";
    let (status, bytes) = app.raw("GET", photo, vec![]).await;
    assert_eq!((status.as_u16(), bytes.as_slice()), (200, JPEG));
    assert_eq!(app.raw("POST", uri, JPEG.to_vec()).await.0, 403);
    assert_eq!(app.send("DELETE", photo, Value::Null).await.0, 403);
    app.cookie = String::new();
    assert_eq!(app.raw("GET", photo, vec![]).await.0, 401);
    app.cookie = ana;

    let (status, left) = app.send("DELETE", photo, Value::Null).await;
    assert_eq!((status, left), (200, json!([{"id": 2}])));
    assert_eq!(app.photo_files(), 2);

    // Confirming locks them; deleting the package removes them.
    app.send("PATCH", "/api/packages/1", json!({"destination": "Shop"}))
        .await;
    app.send("PATCH", "/api/bowls/1", json!({"serial": "SN1"}))
        .await;
    app.send("POST", "/api/bowls/1/verify", Value::Null).await;
    assert_eq!(
        app.send("POST", "/api/packages/1/close", Value::Null)
            .await
            .0,
        200
    );
    assert_eq!(app.raw("POST", uri, JPEG.to_vec()).await.0, 409);
    assert_eq!(
        app.send("DELETE", "/api/package-photos/2", Value::Null)
            .await
            .0,
        409
    );
    app.send("POST", "/api/packages/1/reopen", Value::Null)
        .await;
    assert_eq!(
        app.send("DELETE", "/api/packages/1", Value::Null).await.0,
        204
    );
    assert_eq!(app.photo_files(), 0);
}
