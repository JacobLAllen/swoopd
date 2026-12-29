use crate::config::{Config, APP_NAME};
use crate::error::{AppError, AppResult};
use axum::body::Body;
use axum::extract::{FromRequest, Request};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use serde::de::DeserializeOwned;
use std::path::{Component, Path, PathBuf};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio_util::io::ReaderStream;

/// JSON extractor that turns rejection messages into the API error shape.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(req, state).await {
            Ok(axum::Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(AppError::bad_request(rejection.body_text())),
        }
    }
}

pub fn is_https(headers: &HeaderMap, config: &Config) -> bool {
    if let Some(url) = &config.public_url {
        if url.to_ascii_lowercase().starts_with("https://") {
            return true;
        }
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .map(|proto| proto.split(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

/// Public base URL for links. Uses PUBLIC_URL when configured, otherwise the
/// request host and forwarded protocol.
pub fn base_url(headers: &HeaderMap, config: &Config) -> String {
    if let Some(url) = &config.public_url {
        return url.clone();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .unwrap_or("localhost:3000");
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .map(|proto| proto.split(',').next().unwrap_or("http").trim().to_ascii_lowercase())
        .filter(|proto| proto == "http" || proto == "https")
        .unwrap_or_else(|| "http".to_string());
    format!("{proto}://{host}")
}

enum ByteRange {
    None,
    Partial(u64, u64),
    Unsatisfiable,
}

fn parse_range(value: &str, total: u64) -> ByteRange {
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return ByteRange::None;
    };
    if spec.contains(',') {
        return ByteRange::None;
    }
    let Some((start_raw, end_raw)) = spec.trim().split_once('-') else {
        return ByteRange::None;
    };
    if total == 0 {
        return ByteRange::Unsatisfiable;
    }
    if start_raw.is_empty() {
        let Ok(suffix) = end_raw.trim().parse::<u64>() else {
            return ByteRange::None;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        return ByteRange::Partial(total.saturating_sub(suffix), total - 1);
    }
    let Ok(start) = start_raw.trim().parse::<u64>() else {
        return ByteRange::None;
    };
    if start >= total {
        return ByteRange::Unsatisfiable;
    }
    let end = if end_raw.trim().is_empty() {
        total - 1
    } else {
        match end_raw.trim().parse::<u64>() {
            Ok(value) => value.min(total - 1),
            Err(_) => return ByteRange::None,
        }
    };
    if end < start {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Partial(start, end)
}

fn ascii_fallback(filename: &str) -> String {
    filename
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' && c != ';' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn build_error(message: impl Into<String>) -> AppError {
    AppError::Internal(message.into())
}

/// Stream a file from disk with range support, correct content headers, and
/// optional attachment disposition. `filename` is used for downloads.
#[allow(clippy::too_many_arguments)]
pub async fn stream_file(
    path: &Path,
    mime: &str,
    filename: &str,
    inline: bool,
    request_headers: &HeaderMap,
    head_only: bool,
    cache_control: &str,
    sandbox: bool,
) -> AppResult<Response> {
    let metadata = tokio::fs::metadata(path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found("The file content is no longer available.")
        } else {
            AppError::Internal(format!("cannot read file metadata: {error}"))
        }
    })?;
    let total = metadata.len();

    let range = request_headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(|value| parse_range(value, total))
        .unwrap_or(ByteRange::None);

    if matches!(range, ByteRange::Unsatisfiable) {
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total}"))
            .header(header::ACCEPT_RANGES, "bytes")
            .body(Body::empty())
            .map_err(|error| build_error(error.to_string()));
    }

    let (status, start, length) = match range {
        ByteRange::Partial(start, end) => (StatusCode::PARTIAL_CONTENT, start, end - start + 1),
        _ => (StatusCode::OK, 0, total),
    };

    let mime_value = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disposition = format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        ascii_fallback(filename),
        urlencoding::encode(filename)
    );
    let disposition_value = HeaderValue::from_str(&disposition)
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime_value)
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, disposition_value)
        .header(header::CACHE_CONTROL, cache_control)
        .header("x-content-type-options", "nosniff");
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{}", start + length - 1, total),
        );
    }
    if sandbox {
        builder = builder.header(header::CONTENT_SECURITY_POLICY, "sandbox");
    }

    if head_only || length == 0 {
        return builder
            .body(Body::empty())
            .map_err(|error| build_error(error.to_string()));
    }

    let mut file = File::open(path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found("The file content is no longer available.")
        } else {
            AppError::Internal(format!("cannot open file: {error}"))
        }
    })?;
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await?;
    }
    let stream = ReaderStream::with_capacity(file.take(length), 64 * 1024);
    builder
        .body(Body::from_stream(stream))
        .map_err(|error| build_error(error.to_string()))
}

pub fn escape_html(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 16);
    for ch in value.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(ch),
        }
    }
    output
}

fn public_shell(title: &str, body: &str) -> String {
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<meta name="theme-color" content="#0b0c0f">
<title>{title} · {app}</title>
<style>
  /* Ember / Carbon / Bone — matches the app's always-dark public stages. */
  :root {{ color-scheme: dark; --carbon:#0b0c0f; --surface:#13151a; --ink:#f4f0e7; --muted:#a3a3aa; --faint:#85878f;
    --line:#23262e; --line-strong:#363a45; --ember:#ff6a35; --ember-ink:#1a0c06; }}
  * {{ box-sizing:border-box; }}
  html {{ -webkit-text-size-adjust:100%; }}
  body {{ margin:0; min-height:100vh; min-height:100dvh; display:grid; place-items:center; padding:24px 20px;
    background:
      radial-gradient(58% 44% at 12% 4%, rgba(255,106,53,.17), transparent 64%),
      radial-gradient(circle at 1px 1px, rgba(244,240,231,.06) 1px, transparent 1.4px) 0 0 / 24px 24px,
      var(--carbon);
    color:var(--ink); font-family:"Manrope", ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;
    font-size:15px; line-height:1.5; -webkit-font-smoothing:antialiased; }}
  .card {{ width:min(100%, 440px); background:var(--surface); border:1px solid var(--line); border-radius:22px;
    padding:30px 32px 24px; box-shadow:0 34px 80px -20px rgba(0,0,0,.75), inset 0 1px 0 rgba(244,240,231,.05); }}
  .brand {{ display:flex; align-items:center; gap:10px; margin-bottom:28px; color:var(--ink);
    font-size:20px; font-weight:800; letter-spacing:-.035em; line-height:1; text-transform:lowercase; }}
  .mark {{ width:32px; height:32px; flex:none; border-radius:10px; background:var(--ember); display:grid; place-items:center;
    box-shadow:0 8px 20px -6px rgba(255,106,53,.55); }}
  .icon {{ width:52px; height:52px; border-radius:16px; background:var(--ember); display:grid; place-items:center; margin-bottom:20px;
    box-shadow:0 10px 24px -8px rgba(255,106,53,.5); }}
  .code {{ margin:0 0 8px; color:var(--ember); font-size:15px; font-weight:800; letter-spacing:.02em; font-variant-numeric:tabular-nums; }}
  h1 {{ margin:0 0 8px; font-size:clamp(26px, 7vw, 31px); font-weight:800; letter-spacing:-.035em; line-height:1.08; text-wrap:balance; }}
  p {{ margin:0; color:var(--muted); font-size:15px; line-height:1.55; text-wrap:pretty; overflow-wrap:anywhere; }}
  form {{ margin-top:24px; display:grid; gap:12px; }}
  label {{ font-size:13px; font-weight:700; color:var(--ink); }}
  input[type=password] {{ width:100%; height:48px; border:1px solid var(--line-strong); border-radius:12px; padding:0 14px;
    font:inherit; font-size:15px; background:#0d0f13; color:var(--ink); outline:none;
    transition:border-color .16s ease, box-shadow .16s ease; }}
  input[type=password]::placeholder {{ color:var(--faint); }}
  input[type=password]:focus {{ border-color:var(--ember); box-shadow:0 0 0 3px rgba(255,106,53,.28); }}
  button {{ position:relative; isolation:isolate; overflow:hidden; height:48px; border:0; border-radius:12px; background:var(--ember); color:var(--ember-ink);
    font:inherit; font-weight:800; font-size:15px; cursor:pointer; display:flex; align-items:center; justify-content:center; gap:8px;
    transition:background-color .16s ease, transform .2s cubic-bezier(.16,1,.3,1), box-shadow .2s ease; }}
  button::after {{ content:''; position:absolute; inset:0; z-index:-1; border-radius:inherit; pointer-events:none;
    background:linear-gradient(105deg, transparent 32%, rgba(255,255,255,.32) 48%, transparent 64%); transform:translateX(-120%); }}
  button span[aria-hidden] {{ display:inline-block; transition:transform .24s cubic-bezier(.16,1,.3,1); }}
  button:hover {{ background:#ff7d4f; transform:translateY(-1.5px); box-shadow:0 14px 26px -14px rgba(255,106,53,.7); }}
  button:hover span[aria-hidden] {{ transform:translateX(4px); }}
  button:hover::after {{ animation:sheen .62s cubic-bezier(.16,1,.3,1); }}
  button:active {{ transform:translateY(0) scale(.97); }}
  button:focus-visible, a:focus-visible {{ outline:2px solid var(--ink); outline-offset:3px; }}
  @keyframes sheen {{ from {{ transform:translateX(-120%); }} to {{ transform:translateX(120%); }} }}
  .error {{ margin-top:16px; padding:11px 13px; border-radius:12px; background:rgba(255,96,70,.13); border:1px solid rgba(255,96,70,.34);
    color:#ffa08f; font-size:13px; font-weight:600; line-height:1.45; }}
  .foot {{ margin-top:26px; padding-top:18px; border-top:1px solid var(--line); font-size:12.5px; color:var(--faint);
    display:flex; align-items:center; justify-content:space-between; gap:12px; }}
  .foot a {{ color:var(--ink); font-weight:700; text-decoration:none; text-transform:lowercase; padding-bottom:2px;
    background:linear-gradient(currentColor,currentColor) 0 100% / 0 1.5px no-repeat;
    transition:color .18s ease, background-size .28s cubic-bezier(.16,1,.3,1); }}
  .foot a:hover {{ color:var(--ember); background-size:100% 1.5px; }}
  @media (max-width:420px) {{ .card {{ padding:24px 20px 20px; }} }}
  @media (prefers-reduced-motion:reduce) {{ button, input[type=password], .foot a {{ transition:none; }} button::after {{ display:none; }} }}
</style>
</head>
<body>
  <main class="card">
    <div class="brand">
      <span class="mark"><svg width="17" height="17" viewBox="0 0 24 24" fill="none"><path d="M13.5 2 4 13.2h6.1L9.8 22 20 10.4h-6.4L13.5 2Z" fill="#1a0c06"/></svg></span>
      {app}
    </div>
    {body}
    <div class="foot"><span>Self-hosted file sharing</span><a href="/">{app}</a></div>
  </main>
</body>
</html>"##,
        title = escape_html(title),
        body = body,
        app = APP_NAME
    )
}

pub fn unlock_page(
    title: &str,
    subtitle: &str,
    action: &str,
    error: Option<&str>,
    status: StatusCode,
) -> Response {
    let error_html = error
        .map(|message| format!("<div class=\"error\">{}</div>", escape_html(message)))
        .unwrap_or_default();
    let body = format!(
        r##"<div class="icon"><svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#1a0c06" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg></div>
        <h1>{title}</h1>
        <p>{subtitle}</p>
        {error_html}
        <form method="post" action="{action}">
          <label for="password">Password</label>
          <input id="password" name="password" type="password" placeholder="Enter password" required autofocus autocomplete="current-password">
          <button type="submit">Unlock <span aria-hidden="true">→</span></button>
        </form>"##,
        title = escape_html(title),
        subtitle = escape_html(subtitle),
        error_html = error_html,
        action = escape_html(action),
    );
    (
        status,
        Html(public_shell(title, &body)),
    )
        .into_response()
}

pub fn notice_page(
    eyebrow: &str,
    title: &str,
    message: &str,
    status: StatusCode,
) -> Response {
    let body = format!(
        r##"<div class="icon"><svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#1a0c06" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 8v5"/><path d="M12 16.5v.01"/></svg></div>
        <div class="code">{eyebrow}</div>
        <h1>{title}</h1>
        <p>{message}</p>
        <form method="get" action="/"><button type="submit">Back to {app} <span aria-hidden="true">→</span></button></form>"##,
        eyebrow = escape_html(eyebrow),
        title = escape_html(title),
        message = escape_html(message),
        app = APP_NAME,
    );
    (status, Html(public_shell(title, &body))).into_response()
}

/// Build a path inside the frontend folder from a decoded URL path. Only plain
/// path segments are accepted, so `..`, absolute paths, drive letters, and UNC
/// paths can never escape the folder.
fn safe_static_path(root: &Path, decoded: &str) -> Option<PathBuf> {
    let mut candidate = PathBuf::from(root);
    for component in Path::new(decoded).components() {
        match component {
            Component::Normal(part) => {
                if part.to_str().is_none_or(|text| text.contains('\0')) {
                    return None;
                }
                candidate.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(candidate)
}

/// Serve the built React app. Unknown non-asset routes fall back to index.html.
pub async fn serve_static(
    frontend_dir: &Path,
    request_path: &str,
    method: &Method,
    request_headers: &HeaderMap,
) -> Response {
    let decoded = urlencoding::decode(request_path.trim_start_matches('/'))
        .map(|value| value.into_owned())
        .unwrap_or_default();
    let index_path = frontend_dir.join("index.html");
    let Some(mut candidate) = safe_static_path(frontend_dir, &decoded) else {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    };
    if decoded.is_empty() || candidate.is_dir() {
        candidate = index_path.clone();
    }
    let is_asset = decoded.starts_with("assets/");
    let (path, cache) = if candidate.is_file() {
        let cache = if is_asset {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        (candidate, cache)
    } else if is_asset {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    } else {
        (index_path, "no-cache")
    };

    if !path.is_file() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Html(format!(
                "<!doctype html><title>{app}</title><body style=\"font-family:system-ui;padding:40px;line-height:1.6\"><h1>Frontend is not built</h1><p>Run <code>cd web && npm install && npm run build</code>, then restart the server. The API is available at <code>/api/healthcheck</code>.</p></body>",
                app = APP_NAME
            )),
        )
            .into_response();
    }

    let mime = mime_guess::from_path(&path)
        .first_raw()
        .unwrap_or("application/octet-stream");
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("index.html");
    match stream_file(
        &path,
        mime,
        filename,
        true,
        request_headers,
        method == Method::HEAD,
        cache,
        false,
    )
    .await
    {
        Ok(mut response) => {
            if decoded.is_empty() || !is_asset {
                response.headers_mut().insert(
                    header::X_FRAME_OPTIONS,
                    HeaderValue::from_static("DENY"),
                );
            }
            response
        }
        Err(error) => error.into_response(),
    }
}
