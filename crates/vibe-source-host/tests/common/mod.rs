//! Gemeinsame Test-Hilfen: Host in einem Temp-Verzeichnis, Requests per `oneshot`, Admin-Login.
#![allow(dead_code)]

use std::io::{Cursor, Write};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use vibe_source_host::{SourceHost, SourceHostConfig, SourceHostOptions};

pub const ADMIN_USER: &str = "admin";
pub const ADMIN_PASS: &str = "correct horse battery";

pub struct TestHost {
    pub host: SourceHost,
    pub router: Router,
    pub dir: tempfile::TempDir,
    pub cookie: Option<String>,
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("kein JSON: {:?}", String::from_utf8_lossy(&self.body)))
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

pub fn config(dir: &std::path::Path) -> SourceHostConfig {
    let mut c = SourceHostConfig::new(dir);
    c.admin_username = Some(ADMIN_USER.into());
    c.admin_password = Some(ADMIN_PASS.into());
    c.github_poll_minutes = 0;
    c.gc_interval_minutes = 0;
    c
}

impl TestHost {
    pub async fn new() -> Self {
        Self::with(|_| {}, SourceHostOptions::default()).await
    }

    pub async fn with(f: impl FnOnce(&mut SourceHostConfig), options: SourceHostOptions) -> Self {
        Self::with_extra(f, options, |_| Router::new()).await
    }

    pub async fn with_extra(
        f: impl FnOnce(&mut SourceHostConfig),
        options: SourceHostOptions,
        extra: impl FnOnce(&SourceHost) -> Router,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(dir.path());
        f(&mut c);
        let host = SourceHost::new(c, options).await.expect("Host startet");
        let router = host.router_with(extra(&host));
        TestHost {
            host,
            router,
            dir,
            cookie: None,
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Body>,
        headers: &[(&str, &str)],
    ) -> Resp {
        let mut b = Request::builder().method(method).uri(path);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let req = b.body(body.unwrap_or_else(Body::empty)).unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let body = res.into_body().collect().await.unwrap().to_bytes();
        Resp {
            status,
            headers,
            body,
        }
    }

    /// Admin-Request (Cookie + CSRF-Header, JSON).
    pub async fn admin(&self, method: Method, path: &str, body: Option<Value>) -> Resp {
        let cookie = self.cookie.clone().unwrap_or_default();
        let mut h: Vec<(&str, &str)> = vec![("x-vibe-admin", "1"), ("cookie", cookie.as_str())];
        let body = body.map(|v| {
            h.push(("content-type", "application/json"));
            Body::from(serde_json::to_vec(&v).unwrap())
        });
        self.request(method, path, body, &h).await
    }

    pub async fn admin_raw(&self, method: Method, path: &str, data: Vec<u8>) -> Resp {
        let cookie = self.cookie.clone().unwrap_or_default();
        self.request(
            method,
            path,
            Some(Body::from(data)),
            &[
                ("x-vibe-admin", "1"),
                ("cookie", cookie.as_str()),
                ("content-type", "application/octet-stream"),
            ],
        )
        .await
    }

    pub async fn get(&self, path: &str, headers: &[(&str, &str)]) -> Resp {
        self.request(Method::GET, path, None, headers).await
    }

    pub async fn login(&mut self) {
        let r = self
            .request(
                Method::POST,
                "/admin/api/auth/login",
                Some(Body::from(
                    json!({ "username": ADMIN_USER, "password": ADMIN_PASS }).to_string(),
                )),
                &[("x-vibe-admin", "1"), ("content-type", "application/json")],
            )
            .await;
        assert_eq!(
            r.status,
            StatusCode::OK,
            "{:?}",
            String::from_utf8_lossy(&r.body)
        );
        let set = r.header("set-cookie").unwrap();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
        self.cookie = Some(set.split(';').next().unwrap().to_string());
    }

    pub fn cookie_header(&self) -> String {
        self.cookie.clone().unwrap_or_default()
    }

    /// Gestückelter Upload (Build oder Medium) → Upload-JSON nach `complete`.
    pub async fn upload(&self, kind: &str, filename: &str, data: &[u8], chunk: usize) -> Value {
        let r = self
            .admin(
                Method::POST,
                "/admin/api/uploads",
                Some(json!({ "kind": kind, "filename": filename, "size": data.len() })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        let id = r.json()["id"].as_str().unwrap().to_string();
        let mut off = 0;
        while off < data.len() {
            let end = (off + chunk).min(data.len());
            let r = self
                .admin_raw(
                    Method::PUT,
                    &format!("/admin/api/uploads/{id}?offset={off}"),
                    data[off..end].to_vec(),
                )
                .await;
            assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
            off = end;
        }
        let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(data));
        let r = self
            .admin(
                Method::POST,
                &format!("/admin/api/uploads/{id}/complete"),
                Some(json!({ "sha256": sha })),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
        r.json()
    }

    pub async fn wait_job(&self, id: &str) -> Value {
        for _ in 0..600 {
            let r = self
                .admin(Method::GET, &format!("/admin/api/jobs/{id}"), None)
                .await;
            let j = r.json();
            if j["status"] == "succeeded" || j["status"] == "failed" {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("Job {id} wurde nicht fertig");
    }

    /// Spiel + Version anlegen (öffentlich, veröffentlicht).
    pub async fn game_with_version(&self, id: &str, version: &str) {
        let r = self
            .admin(
                Method::POST,
                "/admin/api/games",
                Some(json!({ "id": id, "title": format!("Spiel {id}"), "visibility": "public" })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        let r = self
            .admin(
                Method::POST,
                &format!("/admin/api/games/{id}/versions"),
                Some(json!({ "version": version, "published": true, "changelog": "- neu" })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    }

    /// Lädt ein ZIP hoch und importiert es als Build; liefert den Job.
    pub async fn import_zip(&self, game: &str, version: &str, platform: &str, zip: &[u8]) -> Value {
        let up = self.upload("build", "build.zip", zip, 64 * 1024).await;
        let r = self
            .admin(
                Method::POST,
                &format!("/admin/api/games/{game}/versions/{version}/builds"),
                Some(json!({ "platform": platform, "source": { "type": "upload", "uploadId": up["id"] }, "replace": true })),
            )
            .await;
        assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
        self.wait_job(r.json()["job"]["id"].as_str().unwrap()).await
    }
}

/// Baut ein ZIP aus `(name, daten)`.
pub fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

pub fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        w,
        h,
        image::Rgb([14, 124, 134]),
    ));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

pub fn sha(data: &[u8]) -> String {
    hex::encode(<sha2::Sha256 as sha2::Digest>::digest(data))
}

pub fn content_type_json(r: &Resp) -> bool {
    r.header(header::CONTENT_TYPE.as_str())
        .is_some_and(|v| v.starts_with("application/json"))
}
