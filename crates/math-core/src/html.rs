//! [`Document`] → one self-contained HTML5 file.

use std::ops::Range;
use std::path::Path;

use askama::Template;
use serde::Serialize;

use crate::config::ScoringConfig;
use crate::error::{Error, Result};
use crate::model::{BlockType, Direction, Document};
use crate::palette::ColorScheme;
use crate::sha256::sha256;

const STYLE_CSS: &str = include_str!("../assets/style.css");
const AI_CSS: &str = include_str!("../assets/ai.css");
const RUNTIME_JS: &str = include_str!("../assets/runtime.js");
const AI_JS: &str = include_str!("../assets/ai.js");

#[cfg(feature = "bundled-fonts")]
const BUNDLED_VAZIRMATN: &[u8] = include_bytes!("../assets/fonts/Vazirmatn.woff2");
#[cfg(feature = "bundled-katex")]
const BUNDLED_KATEX_CSS: &str = include_str!("../assets/katex/katex.prepared.css");
#[cfg(feature = "bundled-katex")]
const BUNDLED_KATEX_JS: &str = include_str!("../assets/katex/katex.min.js");

/// KaTeX stylesheet (fonts already inlined as `data:` URIs) and script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KatexAssets {
    pub css: String,
    pub js: String,
}

/// Where the compiled file gets KaTeX from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum MathAssets {
    /// Embedded in the file: works offline. The shipping default.
    Inline(KatexAssets),
    /// Loaded from jsDelivr: small files for development, needs a network.
    Cdn { version: String },
    /// No renderer; math stays as LaTeX source in `.math` spans.
    #[default]
    None,
}

/// A text font embedded in the compiled file as a `data:` URI, so Persian
/// renders the same on machines that do not have the font installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedFont {
    /// CSS family name, e.g. `Vazirmatn`. Put first in the document's font stack.
    pub family: String,
    /// CSS `font-weight` descriptor: `400`, or a range such as `100 900` for
    /// a variable font.
    pub weight: String,
    pub woff2: Vec<u8>,
}

impl EmbeddedFont {
    /// Reads a WOFF2 file (ideally a subset: every byte ends up in the output).
    pub fn from_file(path: impl AsRef<Path>, family: &str, weight: &str) -> Result<Self> {
        let path = path.as_ref();
        let woff2 = std::fs::read(path).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(EmbeddedFont {
            family: family.to_string(),
            weight: weight.to_string(),
            woff2,
        })
    }

    /// Vazirmatn (variable, weights 100–900), subset to Persian/Arabic and
    /// Latin by `scripts/vendor-fonts.sh` and embedded at compile time
    /// (requires the `bundled-fonts` feature). SIL Open Font License.
    #[cfg(feature = "bundled-fonts")]
    pub fn bundled() -> Self {
        EmbeddedFont {
            family: "Vazirmatn".to_string(),
            weight: "100 900".to_string(),
            woff2: BUNDLED_VAZIRMATN.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiProvider {
    Anthropic,
    OpenAi,
    Gemini,
    /// Any OpenAI-compatible `/chat/completions` server (OpenRouter, Groq, Together,
    /// DeepSeek, vLLM, LM Studio, Ollama, ...). The reader types the base URL into the
    /// settings dialog, so the page must be allowed to connect to any http(s) host.
    Compatible,
}

impl AiProvider {
    pub const ALL: [AiProvider; 4] = [
        AiProvider::Anthropic,
        AiProvider::OpenAi,
        AiProvider::Gemini,
        AiProvider::Compatible,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Compatible => "openai-compatible",
        }
    }

    /// The CSP `connect-src` source expression for this provider: one origin, or
    /// scheme sources for [`AiProvider::Compatible`], whose host is chosen at runtime.
    pub fn origin(self) -> &'static str {
        match self {
            Self::Anthropic => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Compatible => "https: http:",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAi),
            "gemini" => Some(Self::Gemini),
            "openai-compatible" => Some(Self::Compatible),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CustomProvider {
    /// Identifier slug, e.g. "custom", "ollama", "deepseek".
    pub slug: String,
    /// Origin for CSP `connect-src`, e.g. "https://api.deepseek.com" or "http://localhost:11434".
    pub origin: String,
    /// Optional default base URL or endpoint, e.g. "https://api.deepseek.com/v1".
    pub endpoint: Option<String>,
}

impl CustomProvider {
    pub fn new(slug: impl Into<String>, origin: impl Into<String>) -> Self {
        Self {
            slug: slug.into(),
            origin: origin.into(),
            endpoint: None,
        }
    }

    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    /// Parses a custom provider from a URL or `NAME=URL` string.
    ///
    /// The origin is automatically extracted from the URL scheme and authority
    /// (e.g. `https://api.deepseek.com/v1` -> origin `https://api.deepseek.com`).
    pub fn from_spec(spec: &str) -> std::result::Result<Self, String> {
        let spec = spec.trim();
        let (slug, url) = if let Some((name, u)) = spec.split_once('=') {
            (name.trim(), u.trim())
        } else {
            ("custom", spec)
        };

        if slug.is_empty() {
            return Err("custom provider name cannot be empty".to_string());
        }
        if !slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!(
                "invalid custom provider name '{slug}': only alphanumeric, '-', and '_' are allowed"
            ));
        }

        let origin = extract_origin(url).ok_or_else(|| {
            format!(
                "invalid URL for custom AI provider '{slug}': '{url}' (expected http:// or https:// URL)"
            )
        })?;

        Ok(Self {
            slug: slug.to_ascii_lowercase(),
            origin,
            endpoint: Some(url.to_string()),
        })
    }
}

/// Extracts `<scheme>://<host>[:<port>]` from a URL string.
pub fn extract_origin(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = if let Some(stripped) = url.strip_prefix("https://") {
        ("https://", stripped)
    } else {
        let stripped = url.strip_prefix("http://")?;
        ("http://", stripped)
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    Some(format!("{scheme}{authority}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiOptions {
    pub providers: Vec<AiProvider>,
    pub custom_providers: Vec<CustomProvider>,
}

impl AiOptions {
    pub fn is_empty(&self) -> bool {
        self.providers.is_empty() && self.custom_providers.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
pub struct HtmlOptions {
    pub math: MathAssets,
    /// User-selected document colors; the built-in palette leaves the CSS untouched.
    pub palette: ColorScheme,
    /// Overrides the title taken from the document's first heading.
    pub title: Option<String>,
    /// Source basename used as the mind map root when the document has no H1.
    pub source_name: Option<String>,
    /// Text fonts to embed; the first family leads the font stack.
    pub fonts: Vec<EmbeddedFont>,
    pub ai: AiOptions,
    /// Normalised Markdown source corresponding to the compiled document, used to
    /// embed per-block source metadata for in-browser Live Preview editing.
    pub source_markdown: Option<String>,
    /// Byte ranges (within `source_markdown`) belonging to each source file when
    /// multiple files are combined; empty for single-file documents.
    pub source_segments: Vec<Range<usize>>,
    /// Semantic block vocabulary for the in-browser Live Preview classifier.
    /// Empty means "use the built-in scoring config"; see [`build_semantics`].
    pub semantics: Vec<SemanticEntry>,
}

/// Localized badge labels for a semantic block type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SemanticLabel {
    pub en: String,
    pub fa: String,
}

/// One semantic block type as the Live Preview classifier sees it: the kind
/// slug, its localized labels, and the keyword aliases that open it. Built from
/// the same `[[keywords]]` table the Rust classifier reads, so the TOML stays
/// the single source of truth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SemanticEntry {
    pub kind: String,
    pub label: SemanticLabel,
    pub aliases: Vec<String>,
}

/// Derives the Live Preview vocabulary from a scoring config's keyword rules.
pub fn build_semantics(config: &ScoringConfig) -> Vec<SemanticEntry> {
    config
        .keywords
        .iter()
        .map(|rule| SemanticEntry {
            kind: rule.kind.slug().to_string(),
            label: SemanticLabel {
                en: rule.kind.label(Direction::Ltr).to_string(),
                fa: rule.kind.label(Direction::Rtl).to_string(),
            },
            aliases: rule.words.clone(),
        })
        .collect()
}

/// Per-block source metadata embedded into compiled HTML (`#mx-source-data`) so
/// Obsidian-style Live Preview editing works both in-app and in web browsers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceBlockEntry {
    pub id: String,
    pub kind: String,
    pub heading_level: u8,
    pub dir: String,
    pub label: String,
    pub title: String,
    pub proves: String,
    pub proves_title: String,
    pub has_figure: bool,
    pub md: String,
    pub file_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePayload {
    pub version: u8,
    pub direction: String,
    pub title: String,
    pub semantics: Vec<SemanticEntry>,
    pub blocks: Vec<SourceBlockEntry>,
}

/// Builds the serializable source map for `doc` and `options`.
pub fn build_source_payload(doc: &Document, options: &HtmlOptions) -> SourcePayload {
    let rtl = doc.direction == crate::model::Direction::Rtl;
    let title = options
        .title
        .as_deref()
        .or(doc.title.as_deref())
        .unwrap_or(if rtl { "جزوه" } else { "Study guide" });
    let src = options.source_markdown.as_deref();
    let blocks = doc
        .blocks
        .iter()
        .map(|b| {
            let proves = b.proves.as_deref().unwrap_or("").to_string();
            let proves_title = b
                .proves
                .as_deref()
                .and_then(|id| doc.blocks.iter().find(|t| t.id == id))
                .map_or("", |t| t.title.as_str())
                .to_string();
            let file_index = if options.source_segments.is_empty() {
                0
            } else {
                let start_byte = doc
                    .nodes
                    .get(b.span.start)
                    .map(|n| n.source.start)
                    .unwrap_or(0);
                options
                    .source_segments
                    .iter()
                    .position(|seg| seg.contains(&start_byte))
                    .unwrap_or_else(|| {
                        options
                            .source_segments
                            .iter()
                            .rposition(|seg| seg.start <= start_byte)
                            .unwrap_or(0)
                    })
            };
            SourceBlockEntry {
                id: b.id.clone(),
                kind: b.kind.slug().to_string(),
                heading_level: if b.kind == BlockType::Heading {
                    b.heading_level.unwrap_or(2).clamp(1, 6)
                } else {
                    0
                },
                dir: b.direction.as_str().to_string(),
                label: b.kind.label(b.direction).to_string(),
                title: b.title.clone(),
                proves,
                proves_title,
                has_figure: b.html.contains("<svg"),
                md: crate::markdown::raw_block_markdown(doc, b, src),
                file_index,
            }
        })
        .collect();
    SourcePayload {
        version: 1,
        direction: doc.direction.as_str().to_string(),
        title: title.to_string(),
        semantics: if options.semantics.is_empty() {
            build_semantics(&ScoringConfig::default())
        } else {
            options.semantics.clone()
        },
        blocks,
    }
}

/// Renders one [`SemanticBlock`]'s outer HTML matching `document.html`.
pub fn render_block_outer_html(
    doc: &Document,
    block: &crate::model::SemanticBlock,
    has_ai: bool,
) -> String {
    let dir = block.direction.as_str();
    let kind = block.kind.slug();
    if block.kind == BlockType::Heading {
        let lvl = block.heading_level.unwrap_or(2).clamp(1, 6);
        return format!(
            "<h{lvl} id=\"{id}\" class=\"mx-heading\" data-block-id=\"{id}\" data-block-type=\"{kind}\" dir=\"{dir}\">{html}</h{lvl}>",
            id = escape_attr(&block.id),
            html = block.html,
        );
    }
    let proves = block.proves.as_deref().unwrap_or("");
    let proves_title = block
        .proves
        .as_deref()
        .and_then(|id| doc.blocks.iter().find(|t| t.id == id))
        .map_or("", |t| t.title.as_str());
    let has_figure = block.html.contains("<svg");
    let semantic = block.kind.is_semantic();

    let mut out = format!(
        "<section id=\"{id}\" class=\"mx-block mx-{kind}\" data-block-id=\"{id}\" data-block-type=\"{kind}\" dir=\"{dir}\"",
        id = escape_attr(&block.id),
    );
    if !proves.is_empty() {
        out.push_str(&format!(" data-proves=\"{}\"", escape_attr(proves)));
    }
    if semantic {
        out.push_str(&format!(" aria-label=\"{}\"", escape_attr(&block.title)));
    }
    if has_figure {
        out.push_str(" data-mx-figure=\"true\"");
    }
    out.push('>');
    if semantic {
        out.push_str(&format!(
            "<header class=\"mx-block-head\"><span class=\"mx-badge\">{}</span>",
            escape_attr(block.kind.label(block.direction))
        ));
        if !proves.is_empty() {
            out.push_str(&format!(
                "<a class=\"mx-proves\" href=\"#{}\">{}</a>",
                escape_attr(proves),
                escape_attr(proves_title)
            ));
        }
        out.push_str(&format!(
            "<span class=\"mx-actions\" data-block-actions=\"{}\"></span></header>",
            escape_attr(&block.id)
        ));
    } else if has_figure && has_ai {
        out.push_str(&format!(
            "<header class=\"mx-block-head\"><span class=\"mx-actions\" data-block-actions=\"{}\"></span></header>",
            escape_attr(&block.id)
        ));
    }
    out.push_str("<div class=\"mx-block-body\">\n");
    out.push_str(&block.html);
    out.push_str("</div></section>");
    out
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn doc_fingerprint(title: &str, options: &HtmlOptions, doc: &Document) -> String {
    let mut seed = String::new();
    if let Some(name) = &options.source_name {
        seed.push_str(name);
    }
    seed.push('\0');
    seed.push_str(title);
    seed.push('\0');
    for b in doc.blocks.iter().take(12) {
        seed.push_str(&b.id);
        seed.push(':');
        seed.push_str(&b.title);
        seed.push(';');
    }
    let digest = sha256(seed.as_bytes());
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

struct BlockView<'a> {
    id: &'a str,
    kind: &'static str,
    dir: &'static str,
    label: &'static str,
    title: &'a str,
    /// 0 for anything that is not a structural heading.
    heading_level: u8,
    semantic: bool,
    /// Id and title of the block this one proves or answers; empty if none.
    proves: &'a str,
    proves_title: &'a str,
    /// The block carries an SVG from the source; the AI figure panel can
    /// reuse it instead of drawing a new one.
    has_figure: bool,
    html: &'a str,
}

struct TocView<'a> {
    id: &'a str,
    kind: &'static str,
    depth: u8,
    title: &'a str,
}

#[derive(Template)]
#[template(path = "document.html")]
struct DocumentTemplate<'a> {
    title: &'a str,
    doc_id: String,
    lang: &'static str,
    dir: &'static str,
    toc_label: &'static str,
    theme_label: &'static str,
    print_label: &'static str,
    search_label: &'static str,
    search_none: &'static str,
    search_prev: &'static str,
    search_next: &'static str,
    csp: String,
    css: String,
    runtime_js: String,
    ai_js: Option<String>,
    ai_attr: String,
    ai_endpoints: String,
    math_head: String,
    toc: Vec<TocView<'a>>,
    blocks: Vec<BlockView<'a>>,
    mindmap_json: String,
    source_json: String,
    raw_content: &'a str,
}

pub fn render(doc: &Document, options: &HtmlOptions) -> Result<String> {
    render_with_raw_content(doc, options, "")
}

pub fn render_with_raw_content(
    doc: &Document,
    options: &HtmlOptions,
    raw_content: &str,
) -> Result<String> {
    let rtl = doc.direction == crate::model::Direction::Rtl;
    let title = options
        .title
        .as_deref()
        .or(doc.title.as_deref())
        .unwrap_or(if rtl { "جزوه" } else { "Study guide" });

    let runtime_js = normalize_newlines(&format!(
        "{}\n{}\n{}\n{}",
        RUNTIME_JS,
        include_str!("../assets/mindmap.js"),
        include_str!("../assets/graph.js"),
        include_str!("../assets/editor.js")
    ))
    .replace("</script", "<\\/script");
    let katex = match &options.math {
        MathAssets::Inline(katex) => Some(KatexAssets {
            // Keep embedded sources from closing their own element.
            css: katex.css.replace("</style", "<\\/style"),
            js: normalize_newlines(&katex.js).replace("</script", "<\\/script"),
        }),
        _ => None,
    };
    let active_providers: Vec<AiProvider> = AiProvider::ALL
        .into_iter()
        .filter(|p| options.ai.providers.contains(p))
        .collect();
    let has_ai = !options.ai.is_empty();
    let ai_js = if has_ai {
        Some(normalize_newlines(AI_JS).replace("</script", "<\\/script"))
    } else {
        None
    };
    let mut provider_slugs: Vec<String> = active_providers
        .iter()
        .map(|p| p.slug().to_string())
        .collect();
    for custom in &options.ai.custom_providers {
        if !provider_slugs.contains(&custom.slug) {
            provider_slugs.push(custom.slug.clone());
        }
    }
    let ai_attr = if has_ai {
        provider_slugs.join(" ")
    } else {
        String::new()
    };
    let ai_endpoints = if has_ai {
        let pairs: Vec<String> = options
            .ai
            .custom_providers
            .iter()
            .filter_map(|c| c.endpoint.as_ref().map(|ep| format!("{}={}", c.slug, ep)))
            .collect();
        pairs.join(" ")
    } else {
        String::new()
    };
    let mut inline_scripts = vec![runtime_js.as_str()];
    inline_scripts.extend(katex.as_ref().map(|k| k.js.as_str()));
    if let Some(ref js) = ai_js {
        inline_scripts.push(js.as_str());
    }
    let mut css = font_css(&options.fonts);
    css.push_str(STYLE_CSS);
    css.push_str(include_str!("../assets/mindmap.css"));
    css.push_str(include_str!("../assets/graph.css"));
    css.push_str(include_str!("../assets/editor.css"));
    if has_ai {
        css.push_str(AI_CSS);
    }
    if !options.palette.is_default() {
        let palette_css = options.palette.document_css();
        if let Some(pos) = css.find("@media print {") {
            css.insert_str(pos, &palette_css);
        } else {
            css.push_str(&palette_css);
        }
    }
    let mut connect_origins: Vec<String> = active_providers
        .iter()
        .map(|p| p.origin().to_string())
        .collect();
    for custom in &options.ai.custom_providers {
        if !connect_origins.contains(&custom.origin) {
            connect_origins.push(custom.origin.clone());
        }
    }

    let source_json = serde_json::to_string(&build_source_payload(doc, options))
        .expect("source payload contains only strings and integers");
    let doc_id = doc_fingerprint(title, options, doc);

    let template = DocumentTemplate {
        title,
        doc_id,
        lang: if rtl { "fa" } else { "en" },
        dir: doc.direction.as_str(),
        toc_label: if rtl { "فهرست" } else { "Contents" },
        theme_label: if rtl {
            "تغییر پوسته"
        } else {
            "Switch theme"
        },
        print_label: if rtl { "چاپ" } else { "Print" },
        search_label: if rtl {
            "جستجو در متن…"
        } else {
            "Search the text…"
        },
        search_none: if rtl {
            "نتیجه‌ای نیست"
        } else {
            "No results"
        },
        search_prev: if rtl {
            "نتیجهٔ قبلی"
        } else {
            "Previous result"
        },
        search_next: if rtl {
            "نتیجهٔ بعدی"
        } else {
            "Next result"
        },
        csp: content_security_policy(&inline_scripts, &options.math, &connect_origins),
        css: css.replace("</style", "<\\/style"),
        math_head: math_head(&options.math, katex.as_ref()),
        runtime_js,
        ai_js,
        ai_attr,
        ai_endpoints,
        toc: doc
            .toc
            .iter()
            .map(|e| TocView {
                id: &e.id,
                kind: e.kind.slug(),
                depth: e.depth.max(1),
                title: &e.title,
            })
            .collect(),
        blocks: doc
            .blocks
            .iter()
            .map(|b| BlockView {
                id: &b.id,
                kind: b.kind.slug(),
                dir: b.direction.as_str(),
                label: b.kind.label(b.direction),
                title: &b.title,
                heading_level: if b.kind == BlockType::Heading {
                    b.heading_level.unwrap_or(2).clamp(1, 6)
                } else {
                    0
                },
                semantic: b.kind.is_semantic(),
                proves: b.proves.as_deref().unwrap_or(""),
                proves_title: b
                    .proves
                    .as_deref()
                    .and_then(|id| doc.blocks.iter().find(|t| t.id == id))
                    .map_or("", |t| t.title.as_str()),
                has_figure: b.html.contains("<svg"),
                html: &b.html,
            })
            .collect(),
        mindmap_json: serde_json::to_string(&crate::mindmap::extract(
            doc,
            options.source_name.as_deref().unwrap_or(title),
        ))
        .expect("mind map contains only strings and integers"),
        source_json,
        raw_content,
    };
    Ok(template.render()?)
}

fn math_head(math: &MathAssets, inline: Option<&KatexAssets>) -> String {
    match (math, inline) {
        (MathAssets::Inline(_), Some(katex)) => format!(
            "<style id=\"mx-katex-css\">{}</style>\n<script id=\"mx-katex-js\">{}</script>",
            katex.css, katex.js,
        ),
        (MathAssets::Cdn { version }, _) => {
            let version: String = version
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
                .collect();
            format!(
                "<link rel=\"stylesheet\" href=\"{KATEX_CDN}/npm/katex@{version}/dist/katex.min.css\">\n\
                 <script src=\"{KATEX_CDN}/npm/katex@{version}/dist/katex.min.js\"></script>"
            )
        }
        _ => String::new(),
    }
}

/// HTML parsers normalize CRLF and lone CR to LF in script text before CSP
/// hashes are checked, so inline scripts must be hashed and embedded with LF
/// line endings. A Windows checkout (`core.autocrlf`) otherwise produces
/// scripts whose hashes never match and whose CSP therefore blocks them.
fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

const KATEX_CDN: &str = "https://cdn.jsdelivr.net";

/// The policy of the compiled file: nothing is loaded or executed except the
/// scripts Mathia inlined itself (allowed by hash, so an injected `<script>`,
/// event-handler attribute or `javascript:` URL cannot run), inline styles
/// (KaTeX needs them), embedded fonts, and images.
fn content_security_policy(
    inline_scripts: &[&str],
    math: &MathAssets,
    connect_origins: &[impl AsRef<str>],
) -> String {
    let cdn = match math {
        MathAssets::Cdn { .. } => format!(" {KATEX_CDN}"),
        _ => String::new(),
    };
    let hashes: String = inline_scripts
        .iter()
        .map(|script| format!(" 'sha256-{}'", base64(&sha256(script.as_bytes()))))
        .collect();
    let mut csp = format!(
        "default-src 'none'; script-src{hashes}{cdn}; style-src 'unsafe-inline'{cdn}; \
         font-src data:{cdn}; img-src 'self' data: blob: https: http: file:;"
    );
    if !connect_origins.is_empty() {
        let origins = connect_origins
            .iter()
            .map(|s| s.as_ref())
            .collect::<Vec<_>>()
            .join(" ");
        csp.push_str(&format!(" connect-src {origins};"));
    }
    csp.push_str(" base-uri 'none'; form-action 'none'");
    csp
}

/// `@font-face` rules for the embedded fonts, plus the font stack led by them.
fn font_css(fonts: &[EmbeddedFont]) -> String {
    let clean = |text: &str, extra: &[char]| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric() || extra.contains(c))
            .collect()
    };
    let mut css = String::new();
    let mut families: Vec<String> = Vec::new();
    for font in fonts {
        let family = clean(&font.family, &[' ', '-', '_']);
        if family.trim().is_empty() || font.woff2.is_empty() {
            continue;
        }
        let weight = clean(&font.weight, &[' ']);
        let weight = if weight.trim().is_empty() {
            "400"
        } else {
            weight.trim()
        };
        css.push_str(&format!(
            "@font-face{{font-family:\"{family}\";src:url(data:font/woff2;base64,{}) format(\"woff2\");font-weight:{weight};font-display:swap}}\n",
            base64(&font.woff2)
        ));
        if !families.contains(&family) {
            families.push(family);
        }
    }
    if !families.is_empty() {
        let stack: String = families.iter().map(|f| format!("\"{f}\", ")).collect();
        css.push_str(&format!(":root{{--mx-font-embedded:{stack}}}\n"));
    }
    css
}

impl KatexAssets {
    /// Loads a KaTeX `dist/` directory (`katex.min.css`, `katex.min.js`,
    /// `fonts/*.woff2`) and inlines the fonts, so the result needs no files.
    pub fn from_dir(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref();
        let read = |name: &str| {
            let path = dir.join(name);
            std::fs::read(&path).map_err(|source| Error::Io { path, source })
        };
        let css = String::from_utf8_lossy(&read("katex.min.css")?).into_owned();
        let js = String::from_utf8_lossy(&read("katex.min.js")?).into_owned();
        let css = inline_fonts(&css, |file| read(file))?;
        Ok(KatexAssets { css, js })
    }

    /// Pre-bundled KaTeX assets embedded at compile time (requires `bundled-katex` feature).
    #[cfg(feature = "bundled-katex")]
    pub fn bundled() -> Self {
        KatexAssets {
            css: BUNDLED_KATEX_CSS.to_string(),
            js: BUNDLED_KATEX_JS.to_string(),
        }
    }
}

impl MathAssets {
    /// Offline inline KaTeX assets embedded at compile time (requires `bundled-katex` feature).
    #[cfg(feature = "bundled-katex")]
    pub fn bundled() -> Self {
        MathAssets::Inline(KatexAssets::bundled())
    }
}

/// Rewrites every `@font-face` `src:` list to a single embedded WOFF2 source.
/// `load` receives paths relative to the stylesheet (`fonts/KaTeX_Main-Regular.woff2`).
fn inline_fonts(css: &str, mut load: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<String> {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("src:") {
        let (before, after) = rest.split_at(at + "src:".len());
        out.push_str(before);
        let end = after.find([';', '}']).unwrap_or(after.len());
        let (sources, tail) = after.split_at(end);

        let woff2 = sources.split(',').find_map(|source| {
            let open = source.find("url(")? + "url(".len();
            let close = open + source[open..].find(')')?;
            let path = source[open..close].trim().trim_matches(['"', '\'']);
            path.ends_with(".woff2").then_some(path)
        });
        match woff2 {
            Some(path) => {
                let bytes = load(path)?;
                out.push_str("url(data:font/woff2;base64,");
                out.push_str(&base64(&bytes));
                out.push_str(") format(\"woff2\")");
            }
            None => out.push_str(sources),
        }
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |acc, b| (acc << 8) | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ScoringConfig, analyze};

    const SAMPLE: &str = "# آنالیز\n\n**قضیه ۱ (رول).** اگر $f(a)=f(b)$ آنگاه $f'(c)=0$.\n\n\
                          **برهان.** بدیهی است. $\\blacksquare$\n\nTheorem 2. English text.\n";

    fn render_sample(math: MathAssets) -> String {
        let doc = analyze(SAMPLE, &ScoringConfig::default());
        render(
            &doc,
            &HtmlOptions {
                math,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn source_payload_semantics_come_from_the_config_keywords() {
        let doc = analyze("**Theorem 1.** Trivial.", &ScoringConfig::default());
        let payload = build_source_payload(&doc, &HtmlOptions::default());
        let theorem = payload
            .semantics
            .iter()
            .find(|entry| entry.kind == "theorem")
            .expect("theorem entry");
        assert_eq!(theorem.label.en, "Theorem");
        assert_eq!(theorem.label.fa, "قضیه");
        assert!(theorem.aliases.iter().any(|word| word == "thm"));

        // A custom keyword table flows through instead of the built-in defaults.
        let mut config = ScoringConfig::default();
        config.keywords = vec![crate::config::KeywordRule {
            kind: BlockType::Theorem,
            words: vec!["satz".into()],
        }];
        let options = HtmlOptions {
            semantics: build_semantics(&config),
            ..Default::default()
        };
        let payload = build_source_payload(&doc, &options);
        assert_eq!(payload.semantics.len(), 1);
        assert_eq!(payload.semantics[0].aliases, vec!["satz".to_string()]);
        assert!(
            serde_json::to_string(&payload)
                .unwrap()
                .contains("\"semantics\"")
        );
    }

    #[test]
    fn mindmap_payload_is_escaped_roundtrips_and_uses_the_source_basename() {
        let doc = analyze(
            "## Section\n\n**Definition 1.** Let $V$ be a space.",
            &ScoringConfig::default(),
        );
        let options = HtmlOptions {
            source_name: Some("notes<&>.md".into()),
            ..Default::default()
        };
        let html = render(&doc, &options).unwrap();
        let dom = crate::dom::Dom::parse(&html);
        let data = (0..dom.len())
            .find(|&id| dom.attr(id, "id") == Some("mx-mindmap-data"))
            .unwrap();
        let map_data: crate::mindmap::MindMapData =
            serde_json::from_str(&dom.text_content(data)).unwrap();
        assert_eq!(map_data.root.label, "notes<&>.md");
        assert_eq!(map_data.root.children[0].id, doc.blocks[0].id);
        assert!(!html.contains("notes<&>.md"));
        assert!(
            dom.children(data)
                .iter()
                .all(|&id| dom.element(id).is_none())
        );
        assert!(html.contains("foreignObject"));
        assert!(html.contains("mx-graph-panel"));
        assert!(html.contains("mx-graph-node"));
        assert!(html.contains("registerView"));
    }

    #[test]
    fn document_shell_is_rtl_aware() {
        let html = render_sample(MathAssets::None);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains(r#"<html lang="fa" dir="rtl">"#));
        assert!(html.contains("<title>آنالیز</title>"));
        assert!(html.contains(r#"<h1 id="sec-1""#));
    }

    #[test]
    fn blocks_carry_runtime_hooks() {
        let html = render_sample(MathAssets::None);
        assert!(html.contains(
            r#"<section id="block-theorem-1" class="mx-block mx-theorem" data-block-id="block-theorem-1" data-block-type="theorem" dir="rtl""#
        ));
        assert!(html.contains(r#"data-block-id="block-proof-1""#));
        assert!(
            html.contains(r#"data-block-id="block-theorem-2" data-block-type="theorem" dir="ltr""#)
        );
        assert!(html.contains("data-block-actions"));
        assert!(html.contains(r#"<span class="math math-inline">f(a)=f(b)</span>"#));
    }

    #[test]
    fn sidebar_lists_sections_and_blocks() {
        let html = render_sample(MathAssets::None);
        assert!(html.contains(r#"id="mx-toc""#));
        assert!(html.contains(r##"href="#block-theorem-1""##));
        assert!(html.contains("قضیه ۱ (رول)"));
        assert!(html.contains(r##"href="#sec-1""##));
        assert!(html.contains("mx-toc-toggle"));
    }

    #[test]
    fn math_assets_modes() {
        assert!(!render_sample(MathAssets::None).contains("katex.min.js"));
        let cdn = render_sample(MathAssets::Cdn {
            version: "0.16.22\"><x".into(),
        });
        assert!(cdn.contains("katex@0.16.22x/dist/katex.min.js"));

        let inline = render_sample(MathAssets::Inline(KatexAssets {
            css: ".katex{font:x}".into(),
            js: "var katex={};var s='</script>';".into(),
        }));
        assert!(inline.contains(".katex{font:x}"));
        assert!(inline.contains(r"var s='<\/script>';"));
        assert!(!inline.contains("cdn.jsdelivr.net"));
    }

    #[test]
    fn custom_palette_is_injected_before_print_rules() {
        let default_html = render_sample(MathAssets::None);
        assert!(!default_html.contains("--mx-text:#000000;"));

        let doc = analyze(SAMPLE, &ScoringConfig::default());
        let mut palette = crate::ColorScheme::default();
        palette.light.text = "#123456".into();
        palette.dark.background = "#654321".into();
        let html = render(
            &doc,
            &HtmlOptions {
                palette,
                ..Default::default()
            },
        )
        .unwrap();
        let palette_pos = html.find("--mx-text:#123456;").unwrap();
        let print_pos = html.find("@media print {").unwrap();
        assert!(palette_pos < print_pos);
        assert!(html.contains("--mx-bg:#654321;"));
    }

    #[test]
    fn inline_script_hashes_use_normalized_line_endings() {
        let doc = analyze("# آنالیز\n\n$f(x) = x^2$", &ScoringConfig::default());
        let html = render(
            &doc,
            &HtmlOptions {
                math: MathAssets::Inline(KatexAssets {
                    css: ".katex{font:x}".into(),
                    js: "var katex = {};\r\nvar more = 1;\r\n".into(),
                }),
                ai: AiOptions {
                    providers: vec![AiProvider::OpenAi],
                    custom_providers: Vec::new(),
                },
                ..Default::default()
            },
        )
        .unwrap();

        let csp_start = html.find("Content-Security-Policy").unwrap();
        let csp_end = csp_start + html[csp_start..].find('>').unwrap();
        let csp = &html[csp_start..csp_end];

        for id in ["mx-runtime", "mx-katex-js", "mx-ai"] {
            let open = format!("<script id=\"{id}\">");
            let start = html.find(&open).unwrap() + open.len();
            let end = start + html[start..].find("</script>").unwrap();
            let script = &html[start..end];
            assert!(!script.contains('\r'), "{id} still has CRLF line endings");
            let hash = base64(&sha256(script.as_bytes()));
            assert!(
                csp.contains(&format!("'sha256-{hash}'")),
                "CSP does not allow the {id} script"
            );
        }
    }

    #[test]
    fn ai_provider_properties() {
        assert_eq!(AiProvider::Anthropic.slug(), "anthropic");
        assert_eq!(AiProvider::OpenAi.slug(), "openai");
        assert_eq!(AiProvider::Gemini.slug(), "gemini");
        assert_eq!(AiProvider::Compatible.slug(), "openai-compatible");
        assert_eq!(AiProvider::Compatible.origin(), "https: http:");

        assert_eq!(AiProvider::Anthropic.origin(), "https://api.anthropic.com");
        assert_eq!(AiProvider::OpenAi.origin(), "https://api.openai.com");
        assert_eq!(
            AiProvider::Gemini.origin(),
            "https://generativelanguage.googleapis.com"
        );

        assert_eq!(
            AiProvider::from_slug("anthropic"),
            Some(AiProvider::Anthropic)
        );
        assert_eq!(AiProvider::from_slug("openai"), Some(AiProvider::OpenAi));
        assert_eq!(AiProvider::from_slug("gemini"), Some(AiProvider::Gemini));
        assert_eq!(
            AiProvider::from_slug("openai-compatible"),
            Some(AiProvider::Compatible)
        );
        assert_eq!(AiProvider::from_slug("invalid"), None);
        assert_eq!(
            AiProvider::ALL,
            [
                AiProvider::Anthropic,
                AiProvider::OpenAi,
                AiProvider::Gemini,
                AiProvider::Compatible
            ]
        );
    }

    #[test]
    fn ai_embedding_and_csp() {
        let doc = analyze(SAMPLE, &ScoringConfig::default());

        // Disabled -> no connect-src, no mx-ai, no data-mx-ai
        let html_disabled = render(&doc, &HtmlOptions::default()).unwrap();
        assert!(!html_disabled.contains("connect-src"));
        assert!(!html_disabled.contains("id=\"mx-ai\""));
        assert!(!html_disabled.contains("Mathia.ai"));
        assert!(!html_disabled.contains("data-mx-ai"));

        // Enabled with [Gemini, Anthropic]
        let options_enabled = HtmlOptions {
            ai: AiOptions {
                providers: vec![AiProvider::Gemini, AiProvider::Anthropic],
                ..Default::default()
            },
            ..Default::default()
        };
        let html_enabled = render(&doc, &options_enabled).unwrap();

        assert!(html_enabled.contains(
            "connect-src https://api.anthropic.com https://generativelanguage.googleapis.com"
        ));
        assert!(html_enabled.contains(r#"data-mx-ai="anthropic gemini""#));

        // Script present after mx-runtime
        let runtime_pos = html_enabled
            .find(r#"id="mx-runtime""#)
            .expect("mx-runtime present");
        let ai_pos = html_enabled.find(r#"id="mx-ai""#).expect("mx-ai present");
        assert!(runtime_pos < ai_pos, "mx-ai must be after mx-runtime");

        // And its SHA-256 hash in the CSP (compute it the same way content_security_policy does)
        let ai_script = AI_JS.replace("</script", "<\\/script");
        let expected_hash = format!("'sha256-{}'", base64(&sha256(ai_script.as_bytes())));
        let csp_start = html_enabled
            .find("Content-Security-Policy")
            .expect("CSP meta tag");
        let csp_end = html_enabled[csp_start..]
            .find('>')
            .expect("end of meta tag");
        let csp_content = &html_enabled[csp_start..csp_start + csp_end];
        assert!(
            csp_content.contains(&expected_hash),
            "CSP missing ai.js hash: {expected_hash}"
        );
    }

    #[test]
    fn openai_compatible_provider_allows_any_http_host() {
        let doc = analyze(SAMPLE, &ScoringConfig::default());
        let options = HtmlOptions {
            ai: AiOptions {
                providers: vec![AiProvider::Compatible],
                ..Default::default()
            },
            ..Default::default()
        };
        let html = render(&doc, &options).unwrap();
        assert!(html.contains("connect-src https: http:;"));
        assert!(html.contains(r#"data-mx-ai="openai-compatible""#));
        assert!(!html.contains(r#"data-mx-ai-endpoints=""#));
        assert!(!html.contains("api.anthropic.com"));

        // Without it, connections stay pinned to the chosen origins.
        let pinned = HtmlOptions {
            ai: AiOptions {
                providers: vec![AiProvider::OpenAi],
                ..Default::default()
            },
            ..Default::default()
        };
        let html = render(&doc, &pinned).unwrap();
        assert!(html.contains("connect-src https://api.openai.com;"));
        assert!(!html.contains("connect-src https: http:"));
    }

    #[test]
    fn custom_ai_provider_parsing() {
        assert_eq!(
            extract_origin("https://api.deepseek.com/v1/chat/completions"),
            Some("https://api.deepseek.com".into())
        );
        assert_eq!(
            extract_origin("http://localhost:11434"),
            Some("http://localhost:11434".into())
        );
        assert_eq!(
            extract_origin("http://127.0.0.1:8080/v1"),
            Some("http://127.0.0.1:8080".into())
        );
        assert_eq!(extract_origin("not-a-url"), None);
        assert_eq!(extract_origin("ftp://example.com"), None);

        let custom1 = CustomProvider::from_spec("https://api.deepseek.com/v1").unwrap();
        assert_eq!(custom1.slug, "custom");
        assert_eq!(custom1.origin, "https://api.deepseek.com");
        assert_eq!(custom1.endpoint, Some("https://api.deepseek.com/v1".into()));

        let custom2 = CustomProvider::from_spec("ollama=http://localhost:11434").unwrap();
        assert_eq!(custom2.slug, "ollama");
        assert_eq!(custom2.origin, "http://localhost:11434");
        assert_eq!(custom2.endpoint, Some("http://localhost:11434".into()));

        assert!(CustomProvider::from_spec("").is_err());
        assert!(CustomProvider::from_spec("bad slug=http://localhost").is_err());
        assert!(CustomProvider::from_spec("foo=not-a-url").is_err());
    }

    #[test]
    fn custom_ai_provider_embedding_and_csp() {
        let doc = analyze(SAMPLE, &ScoringConfig::default());

        // Custom provider alone
        let options = HtmlOptions {
            ai: AiOptions {
                providers: vec![],
                custom_providers: vec![
                    CustomProvider::from_spec("ollama=http://localhost:11434/v1").unwrap(),
                ],
            },
            ..Default::default()
        };
        let html = render(&doc, &options).unwrap();
        assert!(html.contains("connect-src http://localhost:11434;"));
        assert!(html.contains(r#"data-mx-ai="ollama""#));
        assert!(html.contains(r#"data-mx-ai-endpoints="ollama=http://localhost:11434/v1""#));
        assert!(html.contains(r#"id="mx-ai""#));
        assert!(!html.contains("api.anthropic.com"));

        // Custom provider combined with built-in
        let options_combined = HtmlOptions {
            ai: AiOptions {
                providers: vec![AiProvider::OpenAi],
                custom_providers: vec![
                    CustomProvider::from_spec("https://api.deepseek.com/v1").unwrap(),
                ],
            },
            ..Default::default()
        };
        let html_combined = render(&doc, &options_combined).unwrap();
        assert!(
            html_combined.contains("connect-src https://api.openai.com https://api.deepseek.com;")
        );
        assert!(html_combined.contains(r#"data-mx-ai="openai custom""#));
        assert!(
            html_combined.contains(r#"data-mx-ai-endpoints="custom=https://api.deepseek.com/v1""#)
        );
    }

    #[test]
    fn policy_allows_exactly_the_inlined_scripts() {
        let html = render_sample(MathAssets::Inline(KatexAssets {
            css: ".katex{}".into(),
            js: "window.katex={render:function(){}};".into(),
        }));
        let policy_at = html.find("Content-Security-Policy").expect("CSP meta tag");
        assert!(
            policy_at < html.find("<script").unwrap(),
            "policy precedes every script"
        );
        assert!(policy_at < html.find("<style").unwrap());

        // Every inline script in the file is listed by hash, and nothing else is.
        let mut expected = 0;
        let mut rest = html.as_str();
        while let Some(open) = rest.find("<script") {
            let body_start = open + rest[open..].find('>').unwrap() + 1;
            let body_end = body_start + rest[body_start..].find("</script>").unwrap();
            let hash = base64(&sha256(&rest.as_bytes()[body_start..body_end]));
            assert!(html.contains(&format!("'sha256-{hash}'")), "missing hash");
            expected += 1;
            rest = &rest[body_end..];
        }
        assert_eq!(expected, 2);
        assert_eq!(html.matches("'sha256-").count(), 2);
        assert!(!html.contains("'unsafe-eval'"));
        assert!(html.contains("script-src 'sha256-"));
        assert!(html.contains("base-uri 'none'"));

        let cdn = render_sample(MathAssets::Cdn {
            version: "0.16.22".into(),
        });
        assert!(cdn.contains("https://cdn.jsdelivr.net; style-src"));
    }

    #[test]
    fn raw_html_in_the_source_cannot_inject_markup() {
        let doc = analyze(
            "# T\n\n<script>alert(1)</script>\n\n**Theorem 1.** <img src=x onerror=alert(2)> [x](javascript:alert(3))\n",
            &ScoringConfig::default(),
        );
        let html = render(&doc, &HtmlOptions::default()).unwrap();
        let body = &html[html.find("<main").unwrap()..html.find("</main>").unwrap()];
        assert!(!body.contains("<script") && !body.contains("<img"));
        assert!(!body.contains("javascript:"));
        assert!(body.contains("&lt;script&gt;alert(1)"));
    }

    #[test]
    fn proofs_point_at_their_statement() {
        let html = render_sample(MathAssets::None);
        assert!(html.contains(
            r#"data-block-id="block-proof-1" data-block-type="proof" dir="rtl" data-proves="block-theorem-1""#
        ));
        assert!(
            html.contains(r##"<a class="mx-proves" href="#block-theorem-1">قضیه ۱ (رول)</a>"##)
        );
        assert_eq!(html.matches("data-proves=").count(), 1);
    }

    #[test]
    fn embedded_fonts_lead_the_stack() {
        let doc = analyze(SAMPLE, &ScoringConfig::default());
        let options = HtmlOptions {
            fonts: vec![EmbeddedFont {
                family: "Vazirmatn\";}x{".into(),
                weight: "100 900".into(),
                woff2: b"foo".to_vec(),
            }],
            ..Default::default()
        };
        let html = render(&doc, &options).unwrap();
        assert!(html.contains(
            "@font-face{font-family:\"Vazirmatnx\";src:url(data:font/woff2;base64,Zm9v) format(\"woff2\");font-weight:100 900;font-display:swap}"
        ));
        assert!(html.contains(":root{--mx-font-embedded:\"Vazirmatnx\", }"));
        assert!(!render_sample(MathAssets::None).contains("--mx-font-embedded:\""));
    }

    #[test]
    fn fonts_are_inlined_as_woff2_only() {
        let css = "@font-face{font-family:KaTeX_Main;src:url(fonts/A.woff2) format(\"woff2\"),\
                   url(fonts/A.woff) format(\"woff\"),url(fonts/A.ttf) format(\"truetype\");font-weight:400}.k{src:none}";
        let mut asked = Vec::new();
        let out = inline_fonts(css, |path| {
            asked.push(path.to_string());
            Ok(b"hi!?".to_vec())
        })
        .unwrap();
        assert_eq!(asked, ["fonts/A.woff2"]);
        assert_eq!(
            out,
            "@font-face{font-family:KaTeX_Main;src:url(data:font/woff2;base64,aGkhPw==) format(\"woff2\");font-weight:400}.k{src:none}"
        );
    }

    #[test]
    fn base64_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn newlines_are_normalized_to_lf() {
        assert_eq!(normalize_newlines("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(normalize_newlines("no newlines"), "no newlines");
    }

    #[test]
    fn inline_build_contains_no_http_urls() {
        let sample = "# آنالیز\n\n**قضیه ۱ (رول).** اگر $f(a)=f(b)$ آنگاه $f'(c)=0$.\n\n$$\\int_a^b f(x) dx = 0$$\n";
        let doc = analyze(sample, &ScoringConfig::default());

        let fake_assets = KatexAssets {
            css: "@font-face{font-family:KaTeX_Main;src:url(data:font/woff2;base64,dGVzdA==) format(\"woff2\");}\n.katex{font-size:1em;}".into(),
            js: "window.katex={render:function(){}};".into(),
        };

        let html = render(
            &doc,
            &HtmlOptions {
                math: MathAssets::Inline(fake_assets),
                ..Default::default()
            },
        )
        .unwrap();

        // The bundled runtime writes W3C XML namespace strings (e.g.
        // xmlns="http://www.w3.org/1999/xhtml"); those are not network URLs.
        let non_xmlns_http = html
            .match_indices("http://")
            .filter(|&(idx, _)| !html[idx..].starts_with("http://www.w3.org/"))
            .count();
        assert_eq!(
            non_xmlns_http, 0,
            "Inline build should contain no http:// URLs"
        );
        assert!(
            !html.contains("https://"),
            "Inline build should contain no https:// URLs"
        );
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("mx-katex-css"));
        assert!(html.contains("mx-katex-js"));
    }

    #[test]
    fn vendored_from_dir_build_contains_no_http_urls() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let vendored_dir = manifest_dir.join("assets/katex");
        if vendored_dir.join("katex.min.css").is_file() {
            let assets = KatexAssets::from_dir(&vendored_dir)
                .expect("failed to load vendored KaTeX from dir");
            let doc = analyze("# آنالیز\n\n$f(x) = x^2$", &ScoringConfig::default());
            let html = render(
                &doc,
                &HtmlOptions {
                    math: MathAssets::Inline(assets),
                    ..Default::default()
                },
            )
            .unwrap();

            // KaTeX JS contains W3C XML namespace strings (e.g. xmlns="http://www.w3.org/2000/svg").
            // We ensure there are zero external HTTP/HTTPS network URLs.
            assert!(!html.contains("https://"), "No external HTTPS URLs allowed");
            assert!(!html.contains("cdn.jsdelivr.net"), "Must not depend on CDN");
            assert!(
                !html.contains("src=\"http"),
                "Must not load external scripts"
            );
            assert!(
                !html.contains("href=\"http"),
                "Must not link external stylesheets"
            );
            let non_xmlns_http = html
                .match_indices("http://")
                .filter(|&(idx, _)| !html[idx..].starts_with("http://www.w3.org/"))
                .count();
            assert_eq!(non_xmlns_http, 0, "No external HTTP URLs allowed");
            assert!(html.contains("KaTeX_Main"));
        }
    }

    #[cfg(feature = "bundled-katex")]
    #[test]
    fn bundled_katex_build_contains_no_http_urls() {
        let doc = analyze("# آنالیز\n\n$f(x) = x^2$", &ScoringConfig::default());
        let html = render(
            &doc,
            &HtmlOptions {
                math: MathAssets::bundled(),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(!html.contains("https://"), "No external HTTPS URLs allowed");
        assert!(!html.contains("cdn.jsdelivr.net"), "Must not depend on CDN");
        assert!(
            !html.contains("src=\"http"),
            "Must not load external scripts"
        );
        assert!(
            !html.contains("href=\"http"),
            "Must not link external stylesheets"
        );
        let non_xmlns_http = html
            .match_indices("http://")
            .filter(|&(idx, _)| !html[idx..].starts_with("http://www.w3.org/"))
            .count();
        assert_eq!(non_xmlns_http, 0, "No external HTTP URLs allowed");
        assert!(html.contains("KaTeX_Main"));
    }

    #[test]
    fn embeds_source_payload_with_file_segments_and_doc_id() {
        let part1 = "# Chapter 1\n\n**Theorem 1.** First claim.";
        let part2 = "## Chapter 2\n\nSecond paragraph with $x^2$.";
        let combined = format!("{part1}\n\n{part2}");
        let seg1 = 0..part1.len();
        let seg2 = (part1.len() + 2)..combined.len();
        let doc = analyze(&combined, &ScoringConfig::default());
        let html = render(
            &doc,
            &HtmlOptions {
                source_name: Some("combined.md".into()),
                source_markdown: Some(combined),
                source_segments: vec![seg1, seg2],
                ..Default::default()
            },
        )
        .unwrap();

        assert!(html.contains(r#"data-mx-doc-id=""#));
        assert!(html.contains(r#"id="mx-source-data""#));
        let dom = crate::dom::Dom::parse(&html);
        let src_el = (0..dom.len())
            .find(|&id| dom.attr(id, "id") == Some("mx-source-data"))
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&dom.text_content(src_el)).unwrap();
        let blocks = payload["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0]["fileIndex"], 0);
        assert_eq!(blocks[1]["fileIndex"], 0);
        assert_eq!(blocks[1]["md"], "**Theorem 1.** First claim.");
        assert_eq!(blocks[2]["fileIndex"], 1);
        assert_eq!(blocks[3]["fileIndex"], 1);
        assert_eq!(blocks[3]["md"], "Second paragraph with $x^2$.");
    }

    #[test]
    fn render_block_outer_html_matches_document_template() {
        let doc = analyze(SAMPLE, &ScoringConfig::default());
        let html = render_sample(MathAssets::None);
        for block in &doc.blocks {
            let fragment = render_block_outer_html(&doc, block, false);
            assert!(
                html.contains(&format!("data-block-id=\"{}\"", block.id)),
                "doc missing {}",
                block.id
            );
            assert!(fragment.contains(&format!("id=\"{}\"", block.id)));
        }
    }
}
