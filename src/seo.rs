use crate::error::{ApiError, ApiResult};
use crate::markdown::render_document_html;
use crate::models::{Article, DocumentRow};
use crate::repo;
use crate::state::AppState;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde_json::json;

pub const DEFAULT_DESCRIPTION: &str =
    "Writer 是一张实时的共享纸：和所有人同时编辑同一篇文档，匿名署名 AnonNNNN，随手贴图，所见即所得。";

pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_escape(value: &str) -> String {
    escape_html(value)
}

/// Base public URL used in canonical links, Open Graph tags, sitemap and
/// exported media URLs.
pub fn base_url(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(base) = state.config.public_base_url() {
        return base.to_string();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || ".-:[]".contains(*ch))
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "localhost".to_string());

    let scheme = if state.config.trust_proxy {
        headers
            .get("x-forwarded-proto")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(',').next())
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| value == "http" || value == "https")
            .unwrap_or_else(|| {
                if state.config.secure_cookies {
                    "https".to_string()
                } else {
                    "http".to_string()
                }
            })
    } else if state.config.secure_cookies {
        "https".to_string()
    } else {
        "http".to_string()
    };
    format!("{scheme}://{host}")
}

fn iso_time(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

fn date_time_display(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_default()
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn make_description(text: &str) -> String {
    let collapsed = collapse_whitespace(text);
    if collapsed.is_empty() {
        return DEFAULT_DESCRIPTION.to_string();
    }
    let mut description: String = collapsed.chars().take(150).collect();
    if collapsed.chars().count() > 150 {
        description.push('…');
    }
    description
}

/// Builds the head tags that replace the `<title>Writer</title>` placeholder in
/// the Vite `index.html` shell.
pub fn base_head(title: &str, description: &str, robots: &str) -> String {
    format!(
        "<title>{}</title>\n    <meta name=\"description\" content=\"{}\" />\n    <meta name=\"robots\" content=\"{}\" />",
        escape_html(title),
        escape_html(description),
        escape_html(robots)
    )
}

pub fn new_page_head() -> String {
    base_head(
        "新建文档 · Writer",
        "在 Writer 上新建一张实时共享文档，和所有人同时书写。",
        "noindex, nofollow",
    )
}

pub fn not_found_head() -> String {
    base_head(
        "页面不存在 · Writer",
        DEFAULT_DESCRIPTION,
        "noindex, nofollow",
    )
}

pub fn not_found_body() -> String {
    r#"<div class="seo-page">
  <header class="seo-top"><a class="seo-brand" href="/main"><span class="seo-mark">w.</span><span>Writer</span></a></header>
  <article class="seo-sheet">
    <p class="seo-kicker">404 · NOT FOUND</p>
    <h1 class="seo-title">这张纸不存在</h1>
    <p class="seo-empty">它可能被删除了，或者地址拼错了。</p>
    <p class="seo-note"><a class="md-link" href="/main">回到 /main</a></p>
  </article>
</div>"#
        .to_string()
}

pub fn private_page_head() -> String {
    base_head(
        "私密文档 · Writer",
        DEFAULT_DESCRIPTION,
        "noindex, nofollow",
    )
}

pub struct PublicPage {
    pub head: String,
    pub body: String,
}

/// Builds the full SEO head + static body for a public article.
pub fn render_public_page(article: &Article, document: &DocumentRow, base: &str) -> PublicPage {
    let slug = &article.slug;
    let canonical = format!("{base}/{slug}");
    let rendered = render_document_html(&document.content_md, slug);
    let description = make_description(&document.content_text);
    let title = format!("/{slug} · Writer");
    let indexable = article.is_indexable();
    let robots = if indexable {
        "index, follow, max-image-preview:large"
    } else {
        "noindex, nofollow"
    };
    let image = match &rendered.first_image {
        Some(relative) => format!("{base}{relative}"),
        None => format!("{base}/og-default.png"),
    };
    let og_type = "article";
    let modified = iso_time(document.updated_at);
    let json_ld = json!({
        "@context": "https://schema.org",
        "@type": "WebPage",
        "name": title,
        "url": canonical,
        "description": description,
        "inLanguage": "zh-CN",
        "dateModified": modified,
        "isPartOf": {
            "@type": "WebSite",
            "name": "Writer",
            "url": base
        },
        "publisher": {
            "@type": "Organization",
            "name": "Writer"
        }
    });
    let json_ld_text = serde_json::to_string(&json_ld)
        .unwrap_or_default()
        .replace('<', "\\u003c");

    let head = format!(
        r#"<title>{title}</title>
    <meta name="description" content="{description}" />
    <meta name="robots" content="{robots}" />
    <link rel="canonical" href="{canonical}" />
    <meta property="og:site_name" content="Writer" />
    <meta property="og:type" content="{og_type}" />
    <meta property="og:title" content="{title}" />
    <meta property="og:description" content="{description}" />
    <meta property="og:url" content="{canonical}" />
    <meta property="og:image" content="{image}" />
    <meta property="og:image:alt" content="/{slug} · Writer" />
    <meta property="article:modified_time" content="{modified}" />
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="{title}" />
    <meta name="twitter:description" content="{description}" />
    <meta name="twitter:image" content="{image}" />
    <script type="application/ld+json">{json_ld}</script>"#,
        title = escape_html(&title),
        description = escape_html(&description),
        robots = escape_html(robots),
        canonical = escape_html(&canonical),
        og_type = og_type,
        image = escape_html(&image),
        slug = escape_html(slug),
        modified = escape_html(&modified),
        json_ld = json_ld_text,
    );

    let content_html = if rendered.html.is_empty() {
        "<p class=\"seo-empty\">这篇文档还是空的，等待有人写下第一行。</p>".to_string()
    } else {
        rendered.html
    };
    let body = format!(
        r#"<div class="seo-page">
  <header class="seo-top">
    <a class="seo-brand" href="/main"><span class="seo-mark">w.</span><span>Writer</span></a>
    <span class="seo-pill">公开文档</span>
  </header>
  <article class="seo-sheet">
    <p class="seo-kicker">SHARED DOCUMENT · 实时共享文档</p>
    <h1 class="seo-title">/{slug}</h1>
    <p class="seo-meta">最近更新 · {updated}</p>
    <div class="seo-content md">{content}</div>
    <p class="seo-note">启用 JavaScript 后即可直接参与实时编辑。</p>
  </article>
  <footer class="seo-foot">Writer · 一张实时的共享纸 · {version}</footer>
</div>"#,
        slug = escape_html(slug),
        updated = escape_html(&date_time_display(document.updated_at)),
        content = content_html,
        version = APP_VERSION,
    );

    PublicPage { head, body }
}

/// GET /robots.txt
pub async fn robots_txt(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let base = base_url(&state, &headers);
    let body = format!(
        "User-agent: *\nAllow: /\nDisallow: /api/\nDisallow: /new\n\nSitemap: {base}/sitemap.xml\n"
    );
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        body,
    )
        .into_response()
}

/// GET /sitemap.xml — lists only public, indexable articles.
pub async fn sitemap_xml(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let rows = state
        .db
        .call(|conn| repo::list_indexable_articles(conn).map_err(ApiError::from))
        .await?;
    let base = base_url(&state, &headers);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for (slug, updated_at, created_at) in rows {
        let lastmod = if updated_at > 0 {
            updated_at
        } else {
            created_at
        };
        let loc = format!("{base}/{slug}");
        xml.push_str("  <url>\n");
        xml.push_str(&format!("    <loc>{}</loc>\n", xml_escape(&loc)));
        xml.push_str(&format!(
            "    <lastmod>{}</lastmod>\n",
            DateTime::<Utc>::from_timestamp(lastmod, 0)
                .map(|dt| dt.format("%Y-%m-%d").to_string())
                .unwrap_or_default()
        ));
        xml.push_str("    <changefreq>hourly</changefreq>\n");
        xml.push_str("  </url>\n");
    }
    xml.push_str("</urlset>\n");

    let mut response = Response::new(axum::body::Body::from(xml));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    Ok(response)
}

pub fn noindex_header(response: &mut Response) {
    response.headers_mut().insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
}

pub fn set_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; \
             media-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; \
             frame-ancestors 'none'",
        ),
    );
}

/// Version string shown in the static SEO shell footer.
pub const APP_VERSION: &str = concat!("v", env!("WRITER_APP_VERSION"));

pub fn html_response(status: StatusCode, html: String) -> Response {
    let mut response = Response::new(axum::body::Body::from(html));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}
