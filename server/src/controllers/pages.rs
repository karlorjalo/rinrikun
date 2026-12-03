//! The pages: this server passes each page request on to the page server, a Node server that
//! renders the page (node web/build). Thus the browser sees one address.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::app::state::App;

/// The headers of a request that go on to the page server, and the headers of its answer that come back
const REQUEST_HEADERS: [&str; 6] = ["accept", "accept-language", "cookie", "if-none-match", "if-modified-since", "user-agent"];
const ANSWER_HEADERS: [&str; 7] = ["content-type", "cache-control", "etag", "last-modified", "location", "set-cookie", "vary"];

/// Pass a request on to the page server, and give back its answer (status, headers, body)
fn forward(client: &ureq::Agent, url: &str, headers: &[(String, String)]) -> Result<(u16, Vec<(String, String)>, Vec<u8>), ureq::Error> {
    // This server compresses the answer itself
    let mut request = client.get(url).header("accept-encoding", "identity");
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let mut answer = request.call()?;
    let status = answer.status().as_u16();
    let mut out = Vec::new();
    for name in ANSWER_HEADERS {
        for value in answer.headers().get_all(name) {
            if let Ok(value) = value.to_str() {
                out.push((name.to_string(), value.to_string()));
            }
        }
    }
    let body = answer.body_mut().with_config().limit(64 << 20).read_to_vec()?;
    Ok((status, out, body))
}

/// A page: the page server renders it
pub(super) async fn page(app: &App, request: Request) -> Response {
    let path = request.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_else(|| "/".into());
    let url = format!("{}{}", app.web.trim_end_matches('/'), path);
    let headers: Vec<(String, String)> = REQUEST_HEADERS
        .iter()
        .filter_map(|name| request.headers().get(*name).and_then(|v| v.to_str().ok()).map(|v| (name.to_string(), v.to_string())))
        .collect();
    let client = app.client.clone();
    let answer = tokio::task::spawn_blocking(move || forward(&client, &url, &headers)).await;
    let Ok(Ok((status, headers, body))) = answer else {
        return (StatusCode::BAD_GATEWAY, "The page server does not run. Start it with scripts/restart_servers.ps1.").into_response();
    };
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (header::HeaderName::try_from(name), HeaderValue::from_str(&value)) {
            response.headers_mut().append(name, value);
        }
    }
    response
}
