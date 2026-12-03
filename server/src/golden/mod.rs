//! The golden test: the answers of the server for a database with invented shows, compared with
//! the answers that the files of tests/golden keep.
//!
//! The test protects each answer of the API. It sends requests to the router in this process,
//! and it compares the status, the cache headers and each byte of the body with a file. One file
//! is one request with its answer. The invented database is commands/build/fixture.rs.
//!
//! A change of the code that must not change an answer: the test passes without a change of a
//! file. A change that must change an answer: make the files again, and read their diff in git.
//!
//!     PowerShell:  $env:GOLDEN_WRITE = "1"; cargo test golden; Remove-Item Env:GOLDEN_WRITE
//!     sh:          GOLDEN_WRITE=1 cargo test golden
//!
//! When an answer is different, the test writes it to target/golden-actual, with the name of its file.

mod changes;
mod kept;
mod reads;

use std::io::Read;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, RawQuery};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::routing::get;
use serde_json::Value;
use tower::ServiceExt;

use crate::app::reload::load;
use crate::app::state::{App, Shared};
use crate::commands::build::fixture;
use crate::controllers::router;
use crate::models::lists::Random;

/// The headers of an answer that a file keeps
const KEPT_HEADERS: [&str; 6] = ["cache-control", "content-encoding", "content-type", "etag", "location", "vary"];
/// The headers of a request that the stand-in page shows in its body
const SHOWN_HEADERS: [&str; 8] = ["accept", "accept-encoding", "accept-language", "cookie", "if-modified-since", "if-none-match", "user-agent", "x-secret"];

/// One request of the test
struct Ask {
    method: Method,
    path: String,
    headers: Vec<(&'static str, String)>,
    body: Option<String>,
    short: bool,
}

fn ask(method: Method, path: &str) -> Ask {
    Ask { method, path: path.into(), headers: Vec::new(), body: None, short: false }
}

fn get_of(path: &str) -> Ask {
    ask(Method::GET, path)
}

/// A POST with a JSON body
fn post_of(path: &str, body: Value) -> Ask {
    let mut out = ask(Method::POST, path).header("content-type", "application/json");
    out.body = Some(body.to_string());
    out
}

impl Ask {
    fn method(mut self, method: Method) -> Ask {
        self.method = method;
        self
    }

    fn header(mut self, name: &'static str, value: &str) -> Ask {
        self.headers.push((name, value.into()));
        self
    }

    /// The file keeps only a hash of the body: for a large body that a different file has in full
    fn short(mut self) -> Ask {
        self.short = true;
        self
    }
}

/// The answer to a request
struct Answer {
    etag: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("the answer is JSON")
    }
}

/// A server for a new copy of the invented database, and the files of its answers
struct Server {
    router: Router,
    /// The folder of the files in tests/golden, and the folder for the answers that are different
    files: PathBuf,
    actual: PathBuf,
    /// The number of requests until now: the start of the name of the next file
    count: usize,
    /// GOLDEN_WRITE is set: the test writes the files
    write_files: bool,
    /// The day at the start of the test. The log of the lists has the day of a new list.
    day: String,
    differences: Vec<String>,
    used: Vec<String>,
}

fn today() -> String {
    chrono::Local::now().date_naive().format("%Y-%m-%d").to_string()
}

/// A server in the place of the page server and of the library server: a page that shows the
/// headers of its request, an address that redirects, and a poster. Return its address.
async fn stand_in() -> String {
    let page = |headers: HeaderMap| async move {
        let shown: Vec<String> =
            SHOWN_HEADERS.iter().filter_map(|name| Some(format!("{name}: {}", headers.get(*name)?.to_str().ok()?))).collect();
        let mut answer = HeaderMap::new();
        for (name, value) in [("content-type", "text/html"), ("cache-control", "private"), ("etag", "\"page-1\""), ("set-cookie", "a=1"), ("set-cookie", "b=2"), ("x-not-passed", "1")] {
            answer.append(name, value.parse().unwrap());
        }
        (answer, format!("<p>the stand-in page</p>\n{}\n", shown.join("\n")))
    };
    let poster = |UrlPath(id): UrlPath<String>, RawQuery(query): RawQuery| async move {
        ([(header::CONTENT_TYPE, "IMAGE/PNG; charset=binary")], format!("the poster of {id} with {}", query.unwrap_or_default()))
    };
    let app = Router::new()
        .route("/profile", get(page))
        .route("/old", get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/profile")]) }))
        .route("/Items/{id}/Images/Primary", get(poster))
        .fallback(|| async { (StatusCode::NOT_FOUND, "the stand-in server has no such page") });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// The state of a server for a new copy of the invented database. `name` is the folder of the
/// copy in target/golden-tmp. `changes` gives the server the right to change the data. `other`
/// is the address of the page server and of the library server.
fn invented_app(name: &str, changes: bool, other: &str) -> Shared {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("golden-tmp").join(name);
    let _ = std::fs::remove_dir_all(&folder);
    // The pictures of two anime, as the server keeps the answers of AniList: no request goes to AniList
    let frames = folder.join("anilist_cache").join("frames");
    std::fs::create_dir_all(&frames).unwrap();
    let media = r#"{"id": 103, "status": "FINISHED", "bannerImage": "https://img.example/banner/103.jpg",
        "trailer": {"id": "abcdefgh", "site": "youtube", "thumbnail": null},
        "streamingEpisodes": [{"title": "Episode 2 - Second", "thumbnail": "https://img.example/episode/2.jpg"},
                              {"title": "Episode 1 - First", "thumbnail": "https://img.example/episode/1.jpg"}]}"#;
    std::fs::write(frames.join("103.json"), media).unwrap();
    std::fs::write(frames.join("110.json"), r#"{"id": 110, "status": "RELEASING", "bannerImage": null, "trailer": null, "streamingEpisodes": []}"#).unwrap();
    let db = folder.join("shows.db");
    fixture::write(&db, other).unwrap();
    let loaded = load(&db).unwrap();
    App::new(loaded, db, folder, other.into(), changes, Random::new(2026)).unwrap()
}

impl Server {
    /// Start a server for a new copy of the invented database (see `invented_app`). `name` is
    /// also the folder of the files of its answers.
    fn start(name: &str, changes: bool, other: &str) -> Server {
        let app = invented_app(name, changes, other);
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = project.join("tests").join("golden").join(name);
        let write_files = std::env::var_os("GOLDEN_WRITE").is_some();
        if write_files {
            let _ = std::fs::remove_dir_all(&files);
            std::fs::create_dir_all(&files).unwrap();
        }
        let actual = project.join("target").join("golden-actual").join(name);
        let _ = std::fs::remove_dir_all(&actual);
        Server { router: router(app), files, actual, count: 0, write_files, day: today(), differences: Vec::new(), used: Vec::new() }
    }

    async fn get(&mut self, name: &str, path: &str) -> Answer {
        self.send(name, get_of(path)).await
    }

    async fn post(&mut self, name: &str, path: &str, body: Value) -> Answer {
        self.send(name, post_of(path, body)).await
    }

    /// Send a request, and compare the answer with the file of this request
    async fn send(&mut self, name: &str, ask: Ask) -> Answer {
        let mut request = Request::builder().method(ask.method.clone()).uri(&ask.path);
        for (header, value) in &ask.headers {
            request = request.header(*header, value);
        }
        let request = request.body(ask.body.clone().map(Body::from).unwrap_or_else(Body::empty)).unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();

        let mut text = format!("{} {}\n", ask.method, ask.path);
        for (header, value) in &ask.headers {
            text.push_str(&format!("{header}: {value}\n"));
        }
        if let Some(body) = &ask.body {
            text.push_str(&format!("{body}\n"));
        }
        text.push_str(&format!("\n{}\n", response.status().as_u16()));
        let headers = response.headers().clone();
        let value_of = |name: &str| headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(", ");
        for name in KEPT_HEADERS.iter().chain(&["set-cookie"]) {
            if headers.contains_key(*name) {
                text.push_str(&format!("{name}: {}\n", value_of(name)));
            }
        }
        let mut body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec();
        if value_of("content-encoding") == "gzip" {
            let mut unpacked = Vec::new();
            flate2::read::GzDecoder::new(&body[..]).read_to_end(&mut unpacked).expect("the body is gzip");
            body = unpacked;
        }
        if ask.short {
            text.push_str(&format!("\nsha1 {} of {} bytes\n", sha1_smol::Sha1::from(&body).digest(), body.len()));
        } else {
            // The day of now is not the same in each run
            let shown = String::from_utf8_lossy(&body).replace(&self.day, "<today>").replace(&today(), "<today>");
            text.push_str(&format!("\n{shown}\n"));
        }
        self.compare(name, &text);
        Answer { etag: value_of("etag"), body }
    }

    fn compare(&mut self, name: &str, text: &str) {
        self.count += 1;
        let file = format!("{:02}-{name}.txt", self.count);
        self.used.push(file.clone());
        if self.write_files {
            std::fs::write(self.files.join(&file), text).unwrap();
            return;
        }
        let kept = std::fs::read_to_string(self.files.join(&file)).ok();
        if kept.as_deref() == Some(text) {
            return;
        }
        std::fs::create_dir_all(&self.actual).unwrap();
        std::fs::write(self.actual.join(&file), text).unwrap();
        self.differences.push(match kept {
            None => format!("{file}: no file"),
            Some(kept) => {
                let at = kept.bytes().zip(text.bytes()).position(|(a, b)| a != b).unwrap_or(kept.len().min(text.len()));
                let part = |s: &str| String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(40)..s.len().min(at + 40)]).into_owned();
                format!("{file}: different at byte {at}\n    file:   {:?}\n    answer: {:?}", part(&kept), part(text))
            }
        });
    }

    /// The end of the test: it fails if an answer was different, or if a file has no request
    fn end(mut self) {
        if !self.write_files {
            let files = std::fs::read_dir(&self.files).map(|d| d.filter_map(|f| f.ok()?.file_name().into_string().ok()).collect::<Vec<_>>());
            for file in files.unwrap_or_default() {
                if file.ends_with(".txt") && !self.used.contains(&file) {
                    self.differences.push(format!("{file}: the test has no request for this file"));
                }
            }
        }
        assert!(
            self.differences.is_empty(),
            "{} answers are different from the files of {}:\n{}\nThe answers of now are in {}",
            self.differences.len(),
            self.files.display(),
            self.differences.join("\n"),
            self.actual.display()
        );
    }
}
