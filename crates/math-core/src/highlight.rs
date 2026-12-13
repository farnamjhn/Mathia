//! Compile-time syntax highlighting for fenced code blocks.
//!
//! Code is tokenised into a small set of CSS classes (`tok-kw`, `tok-str`, …)
//! and emitted as `<span>`s around the already-escaped source. This keeps the
//! compiled HTML self-contained: no highlighter script, no network, and the
//! page's Content-Security-Policy is untouched. The text content of the code
//! block is preserved byte for byte, so copy/paste and search still work.

/// Renders a fenced code block as `<pre class="mx-code"><code>…</code></pre>`.
///
/// `language` is the raw fence info string (`rust`, `python`, `{.js}`, …);
/// unknown or empty languages fall back to plain escaped text.
pub fn render_block(language: &str, code: &str) -> String {
    let lang = normalize_language(language);
    let mut out = String::with_capacity(code.len() + 64);
    out.push_str("<pre class=\"mx-code\"");
    if !lang.is_empty() {
        out.push_str(" data-lang=\"");
        out.push_str(&lang);
        out.push('"');
    }
    out.push('>');
    out.push_str("<code");
    if !lang.is_empty() {
        out.push_str(" class=\"language-");
        out.push_str(&lang);
        out.push('"');
    }
    out.push('>');
    out.push_str(&highlight(&lang, code));
    out.push_str("</code></pre>\n");
    out
}

/// Highlights `code` for an already-normalised `language`, returning the inner
/// HTML of the `<code>` element (escaped text plus token spans).
pub fn highlight(language: &str, code: &str) -> String {
    if language == "html" || language == "xml" || language == "svg" {
        return scan_html(code);
    }
    match spec(language) {
        Some(spec) => scan(code, &spec),
        None => {
            let mut out = String::with_capacity(code.len());
            push_escaped(&mut out, code);
            out
        }
    }
}

/// Normalises a fence info string to a canonical language slug.
///
/// Handles `{.rust}`, `rust,ignore`, `Rust` and common aliases; returns an
/// empty string for plain text so no `class`/`data-lang` is emitted.
pub fn normalize_language(raw: &str) -> String {
    let token = raw
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim_start_matches('.')
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match token.as_str() {
        "rs" => "rust",
        "py" | "python3" => "python",
        "js" | "jsx" | "mjs" | "cjs" | "node" => "javascript",
        "ts" | "tsx" => "typescript",
        "c++" | "cc" | "cxx" | "hpp" | "hxx" => "cpp",
        "h" => "c",
        "cs" | "c#" => "csharp",
        "sh" | "shell" | "zsh" | "console" => "bash",
        "yml" => "yaml",
        "md" => "markdown",
        "tex" => "latex",
        "htm" | "xhtml" => "html",
        "txt" | "text" | "plain" | "plaintext" | "none" => "",
        other => other,
    }
    .to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SingleQuote {
    /// `'…'` is a string (Python, JS, SQL, …).
    Str,
    /// `'…'` is a character literal, or a lifetime (Rust) when unmatched.
    Char,
    /// A lone `'` is punctuation.
    None,
}

struct Spec {
    line_comments: &'static [&'static str],
    block_comments: &'static [(&'static str, &'static str)],
    /// Quote characters that open a string (excluding `'`).
    quotes: &'static [char],
    single_quote: SingleQuote,
    /// `"""` / `'''` open a multi-line string.
    triple_quotes: bool,
    /// Quote characters whose strings may span newlines.
    multiline: &'static [char],
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    literals: &'static [&'static str],
    decorators: bool,
    /// `#` at the start of a line opens a preprocessor directive.
    preproc: bool,
    case_insensitive: bool,
    /// An identifier directly before `:` is an attribute/property.
    attr_before_colon: bool,
    /// An identifier directly before `=` is a key.
    attr_before_equals: bool,
}

fn spec(lang: &str) -> Option<Spec> {
    let spec = match lang {
        "rust" => Spec {
            line_comments: &["//"],
            block_comments: &[("/*", "*/")],
            quotes: &['"'],
            single_quote: SingleQuote::Char,
            triple_quotes: false,
            multiline: &[],
            keywords: &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
                "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
                "trait", "type", "unsafe", "use", "where", "while", "yield",
            ],
            types: &[
                "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "str",
                "u8", "u16", "u32", "u64", "u128", "usize", "String", "Vec", "Option", "Result",
                "Box", "Rc", "Arc", "HashMap", "HashSet", "BTreeMap",
            ],
            literals: &["true", "false"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "python" => Spec {
            line_comments: &["#"],
            block_comments: &[],
            quotes: &['"'],
            single_quote: SingleQuote::Str,
            triple_quotes: true,
            multiline: &[],
            keywords: &[
                "and", "as", "assert", "async", "await", "break", "case", "class", "continue",
                "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise",
                "return", "try", "while", "with", "yield",
            ],
            types: &[
                "bool",
                "bytes",
                "dict",
                "float",
                "frozenset",
                "int",
                "list",
                "object",
                "set",
                "str",
                "tuple",
                "type",
            ],
            literals: &["True", "False", "None", "self", "cls"],
            decorators: true,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "javascript" | "typescript" => Spec {
            line_comments: &["//"],
            block_comments: &[("/*", "*/")],
            quotes: &['"', '`'],
            single_quote: SingleQuote::Str,
            triple_quotes: false,
            multiline: &['`'],
            keywords: &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "finally",
                "for",
                "from",
                "function",
                "get",
                "if",
                "import",
                "in",
                "instanceof",
                "let",
                "new",
                "of",
                "return",
                "set",
                "static",
                "super",
                "switch",
                "throw",
                "try",
                "typeof",
                "var",
                "void",
                "while",
                "with",
                "yield",
            ],
            types: &[
                "any", "bigint", "boolean", "never", "number", "object", "string", "symbol",
                "unknown", "void",
            ],
            literals: &[
                "true",
                "false",
                "null",
                "undefined",
                "NaN",
                "Infinity",
                "this",
            ],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "c" | "cpp" | "java" | "csharp" | "swift" | "kotlin" => Spec {
            line_comments: &["//"],
            block_comments: &[("/*", "*/")],
            quotes: &['"'],
            single_quote: SingleQuote::Char,
            triple_quotes: false,
            multiline: &[],
            keywords: &[
                "abstract",
                "auto",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "constexpr",
                "continue",
                "default",
                "defer",
                "delete",
                "do",
                "else",
                "enum",
                "extends",
                "extern",
                "final",
                "finally",
                "for",
                "foreach",
                "goto",
                "if",
                "implements",
                "import",
                "inline",
                "instanceof",
                "interface",
                "internal",
                "namespace",
                "new",
                "operator",
                "override",
                "package",
                "private",
                "protected",
                "public",
                "record",
                "register",
                "return",
                "sealed",
                "sizeof",
                "static",
                "struct",
                "switch",
                "synchronized",
                "template",
                "this",
                "throw",
                "throws",
                "try",
                "typedef",
                "typename",
                "union",
                "using",
                "virtual",
                "volatile",
                "while",
            ],
            types: &[
                "bool", "boolean", "byte", "char", "decimal", "double", "float", "int", "long",
                "short", "signed", "size_t", "string", "String", "unsigned", "void", "wchar_t",
            ],
            literals: &["true", "false", "null", "nullptr", "NULL"],
            decorators: true,
            preproc: true,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "go" => Spec {
            line_comments: &["//"],
            block_comments: &[("/*", "*/")],
            quotes: &['"', '`'],
            single_quote: SingleQuote::Char,
            triple_quotes: false,
            multiline: &['`'],
            keywords: &[
                "break",
                "case",
                "chan",
                "const",
                "continue",
                "default",
                "defer",
                "else",
                "fallthrough",
                "for",
                "func",
                "go",
                "goto",
                "if",
                "import",
                "interface",
                "map",
                "package",
                "range",
                "return",
                "select",
                "struct",
                "switch",
                "type",
                "var",
            ],
            types: &[
                "any",
                "bool",
                "byte",
                "complex64",
                "complex128",
                "error",
                "float32",
                "float64",
                "int",
                "int8",
                "int16",
                "int32",
                "int64",
                "rune",
                "string",
                "uint",
                "uint8",
                "uint16",
                "uint32",
                "uint64",
                "uintptr",
            ],
            literals: &["true", "false", "nil", "iota"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "bash" => Spec {
            line_comments: &["#"],
            block_comments: &[],
            quotes: &['"', '`'],
            single_quote: SingleQuote::Str,
            triple_quotes: false,
            multiline: &[],
            keywords: &[
                "break", "case", "cd", "continue", "do", "done", "echo", "elif", "else", "esac",
                "exit", "export", "fi", "for", "function", "if", "in", "local", "read", "return",
                "set", "shift", "source", "then", "unset", "while",
            ],
            types: &[],
            literals: &["true", "false"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "sql" => Spec {
            line_comments: &["--"],
            block_comments: &[("/*", "*/")],
            quotes: &['"', '`'],
            single_quote: SingleQuote::Str,
            triple_quotes: false,
            multiline: &[],
            keywords: &[
                "all",
                "alter",
                "and",
                "as",
                "asc",
                "between",
                "by",
                "case",
                "create",
                "cross",
                "delete",
                "desc",
                "distinct",
                "drop",
                "else",
                "end",
                "exists",
                "foreign",
                "from",
                "full",
                "group",
                "having",
                "in",
                "index",
                "inner",
                "insert",
                "into",
                "is",
                "join",
                "key",
                "left",
                "like",
                "limit",
                "not",
                "null",
                "offset",
                "on",
                "or",
                "order",
                "outer",
                "primary",
                "references",
                "right",
                "select",
                "set",
                "table",
                "then",
                "union",
                "unique",
                "update",
                "values",
                "view",
                "when",
                "where",
            ],
            types: &[
                "bigint",
                "boolean",
                "char",
                "date",
                "decimal",
                "double",
                "float",
                "int",
                "integer",
                "numeric",
                "serial",
                "text",
                "time",
                "timestamp",
                "varchar",
            ],
            literals: &["true", "false", "null"],
            decorators: false,
            preproc: false,
            case_insensitive: true,
            attr_before_colon: false,
            attr_before_equals: false,
        },
        "json" => Spec {
            line_comments: &[],
            block_comments: &[],
            quotes: &['"'],
            single_quote: SingleQuote::None,
            triple_quotes: false,
            multiline: &[],
            keywords: &[],
            types: &[],
            literals: &["true", "false", "null"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: true,
            attr_before_equals: false,
        },
        "toml" => Spec {
            line_comments: &["#"],
            block_comments: &[],
            quotes: &['"'],
            single_quote: SingleQuote::Str,
            triple_quotes: true,
            multiline: &[],
            keywords: &[],
            types: &[],
            literals: &["true", "false"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: false,
            attr_before_equals: true,
        },
        "yaml" => Spec {
            line_comments: &["#"],
            block_comments: &[],
            quotes: &['"'],
            single_quote: SingleQuote::Str,
            triple_quotes: false,
            multiline: &[],
            keywords: &[],
            types: &[],
            literals: &["true", "false", "null", "yes", "no", "on", "off"],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: true,
            attr_before_equals: false,
        },
        "css" => Spec {
            line_comments: &[],
            block_comments: &[("/*", "*/")],
            quotes: &['"'],
            single_quote: SingleQuote::Str,
            triple_quotes: false,
            multiline: &[],
            keywords: &[
                "charset",
                "container",
                "font-face",
                "import",
                "keyframes",
                "layer",
                "media",
                "namespace",
                "page",
                "property",
                "scope",
                "supports",
            ],
            types: &[],
            literals: &[],
            decorators: false,
            preproc: false,
            case_insensitive: false,
            attr_before_colon: true,
            attr_before_equals: false,
        },
        _ => return None,
    };
    Some(spec)
}

fn scan(code: &str, spec: &Spec) -> String {
    let mut out = String::with_capacity(code.len() + code.len() / 4);
    let mut i = 0usize;
    let mut line_start = true;
    while i < code.len() {
        let rest = &code[i..];
        let first = rest.chars().next().unwrap();

        if spec.preproc && line_start && first == '#' {
            let end = rest.find('\n').unwrap_or(rest.len());
            push_tok(&mut out, "pre", &rest[..end]);
            i += end;
            line_start = false;
            continue;
        }

        if let Some((open, close)) = spec
            .block_comments
            .iter()
            .find(|(open, _)| rest.starts_with(open))
        {
            let end = rest[open.len()..]
                .find(close)
                .map(|p| open.len() + p + close.len())
                .unwrap_or(rest.len());
            push_tok(&mut out, "com", &rest[..end]);
            line_start = rest[..end].ends_with('\n');
            i += end;
            continue;
        }

        if spec
            .line_comments
            .iter()
            .any(|prefix| rest.starts_with(prefix))
        {
            let end = rest.find('\n').unwrap_or(rest.len());
            push_tok(&mut out, "com", &rest[..end]);
            i += end;
            line_start = false;
            continue;
        }

        if first == '\'' {
            match spec.single_quote {
                SingleQuote::Str => {
                    let end = string_end(rest, spec.triple_quotes, false);
                    push_tok(&mut out, "str", &rest[..end]);
                    line_start = rest[..end].ends_with('\n');
                    i += end;
                    continue;
                }
                SingleQuote::Char => {
                    if let Some(end) = char_literal_end(rest) {
                        push_tok(&mut out, "str", &rest[..end]);
                        i += end;
                        line_start = false;
                        continue;
                    }
                    push_char(&mut out, '\'');
                    i += 1;
                    line_start = false;
                    continue;
                }
                SingleQuote::None => {}
            }
        }

        if spec.quotes.contains(&first) {
            let multiline = spec.multiline.contains(&first);
            let end = string_end(rest, spec.triple_quotes, multiline);
            push_tok(&mut out, "str", &rest[..end]);
            line_start = rest[..end].ends_with('\n');
            i += end;
            continue;
        }

        if spec.decorators && first == '@' {
            let len = ident_len(&rest[1..]) + 1;
            push_tok(&mut out, "attr", &rest[..len]);
            i += len;
            line_start = false;
            continue;
        }

        if first.is_ascii_digit() {
            let len = number_len(rest);
            push_tok(&mut out, "num", &rest[..len]);
            i += len;
            line_start = false;
            continue;
        }

        if first.is_ascii_alphabetic() || first == '_' {
            let len = ident_len(rest);
            let word = &rest[..len];
            let after = rest[len..].trim_start();
            let is_call = after.starts_with('(');
            let is_attr = (spec.attr_before_colon && after.starts_with(':'))
                || (spec.attr_before_equals && after.starts_with('='));
            let class = if is_attr {
                Some("attr")
            } else {
                classify(word, spec).or(if is_call { Some("fn") } else { None })
            };
            match class {
                Some(class) => push_tok(&mut out, class, word),
                None => push_escaped(&mut out, word),
            }
            i += len;
            line_start = false;
            continue;
        }

        match first {
            '\n' => line_start = true,
            c if c.is_whitespace() => {}
            _ => line_start = false,
        }
        push_char(&mut out, first);
        i += first.len_utf8();
    }
    out
}

fn classify(word: &str, spec: &Spec) -> Option<&'static str> {
    let lookup = if spec.case_insensitive {
        word.to_ascii_lowercase()
    } else {
        word.to_string()
    };
    let lookup = lookup.as_str();
    if spec.keywords.contains(&lookup) {
        Some("kw")
    } else if spec.types.contains(&lookup) {
        Some("type")
    } else if spec.literals.contains(&lookup) {
        Some("lit")
    } else {
        None
    }
}

/// End (exclusive) of a string literal starting at `rest[0]`.
fn string_end(rest: &str, triple: bool, multiline: bool) -> usize {
    let quote = rest.chars().next().unwrap();
    let quote_len = quote.len_utf8();
    let mut delim_len = quote_len;
    if triple {
        let mut chars = rest.chars();
        if chars.next() == Some(quote) && chars.next() == Some(quote) && chars.next() == Some(quote)
        {
            delim_len = quote_len * 3;
        }
    }
    let spans_lines = multiline || delim_len > quote_len;
    let delim = &rest[..delim_len];
    let mut i = delim_len;
    while i < rest.len() {
        if rest[i..].starts_with(delim) {
            return i + delim_len;
        }
        let c = rest[i..].chars().next().unwrap();
        if c == '\\' {
            i += 1;
            if let Some(next) = rest[i..].chars().next() {
                i += next.len_utf8();
            }
            continue;
        }
        if c == '\n' && !spans_lines {
            return i;
        }
        i += c.len_utf8();
    }
    rest.len()
}

/// End (exclusive) of a character literal such as `'a'` or `'\n'`.
fn char_literal_end(rest: &str) -> Option<usize> {
    let mut i = 1;
    let c = rest[i..].chars().next()?;
    if c == '\\' {
        i += 1;
        let escaped = rest[i..].chars().next()?;
        i += escaped.len_utf8();
    } else if c == '\'' {
        return None;
    } else {
        i += c.len_utf8();
    }
    rest[i..].starts_with('\'').then_some(i + 1)
}

fn ident_len(s: &str) -> usize {
    s.char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn number_len(s: &str) -> usize {
    let b = s.as_bytes();
    let prefixed =
        b.len() >= 2 && b[0] == b'0' && matches!(b[1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O');
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let ok = c.is_ascii_digit()
            || c == b'_'
            || c == b'.'
            || (prefixed && c.is_ascii_hexdigit())
            || (i > 0 && matches!(c, b'e' | b'E' | b'p' | b'P'))
            || (i > 0 && matches!(c, b'+' | b'-') && matches!(b[i - 1], b'e' | b'E' | b'p' | b'P'));
        if !ok {
            break;
        }
        i += 1;
    }
    i
}

fn scan_html(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + code.len() / 4);
    let mut i = 0usize;
    while i < code.len() {
        let rest = &code[i..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map(|p| p + 3).unwrap_or(rest.len());
            push_tok(&mut out, "com", &rest[..end]);
            i += end;
        } else if rest.starts_with('<') {
            let mut j = 1;
            let mut quote: Option<char> = None;
            while j < rest.len() {
                let c = rest[j..].chars().next().unwrap();
                if let Some(q) = quote {
                    if c == q {
                        quote = None;
                    }
                } else if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '>' {
                    j += c.len_utf8();
                    break;
                }
                j += c.len_utf8();
            }
            out.push_str(&highlight_tag(&rest[..j]));
            i += j;
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            push_escaped(&mut out, &rest[..end]);
            i += end;
        }
    }
    out
}

fn highlight_tag(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len() + 16);
    let mut i = 0usize;
    push_char(&mut out, '<');
    i += 1;
    if tag[i..].starts_with('/') {
        push_char(&mut out, '/');
        i += 1;
    }
    let start = i;
    while i < tag.len() {
        let c = tag[i..].chars().next().unwrap();
        if c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_') {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    if i > start {
        push_tok(&mut out, "tag", &tag[start..i]);
    }
    while i < tag.len() {
        let c = tag[i..].chars().next().unwrap();
        if c == '>' {
            push_char(&mut out, '>');
            break;
        }
        if c == '/' && tag[i + 1..].starts_with('>') {
            push_char(&mut out, '/');
            push_char(&mut out, '>');
            break;
        }
        if c.is_whitespace() {
            push_char(&mut out, c);
            i += c.len_utf8();
            continue;
        }
        if c == '"' || c == '\'' {
            let end = tag[i + c.len_utf8()..]
                .find(c)
                .map(|p| i + c.len_utf8() + p + c.len_utf8())
                .unwrap_or(tag.len());
            push_tok(&mut out, "str", &tag[i..end]);
            i = end;
            continue;
        }
        if c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_' | '@' | '.') {
            let attr_start = i;
            while i < tag.len() {
                let a = tag[i..].chars().next().unwrap();
                if a.is_ascii_alphanumeric() || matches!(a, '-' | ':' | '_' | '@' | '.') {
                    i += a.len_utf8();
                } else {
                    break;
                }
            }
            push_tok(&mut out, "attr", &tag[attr_start..i]);
            continue;
        }
        push_char(&mut out, c);
        i += c.len_utf8();
    }
    out
}

fn push_tok(out: &mut String, class: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    out.push_str("<span class=\"tok-");
    out.push_str(class);
    out.push_str("\">");
    push_escaped(out, text);
    out.push_str("</span>");
}

fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        push_char(out, c);
    }
}

fn push_char(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        _ => out.push(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(html: &str) -> String {
        let mut out = String::new();
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            out.push_str(&rest[..at]);
            let Some(end) = rest[at..].find('>') else {
                break;
            };
            rest = &rest[at + end + 1..];
        }
        out.push_str(rest);
        out.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }

    #[test]
    fn normalises_aliases_and_fence_info() {
        assert_eq!(normalize_language("Rust"), "rust");
        assert_eq!(normalize_language("{.js}"), "javascript");
        assert_eq!(normalize_language("python,ignore"), "python");
        assert_eq!(normalize_language(""), "");
        assert_eq!(normalize_language("text"), "");
    }

    #[test]
    fn rust_tokens_keep_exact_text() {
        let code = "fn main() {\n    let x: i32 = 42; // hi\n}\n";
        let html = highlight("rust", code);
        assert!(html.contains("tok-kw"), "{html}");
        assert!(html.contains("tok-num"), "{html}");
        assert!(html.contains("tok-com"), "{html}");
        assert_eq!(text_of(&html), code);
    }

    #[test]
    fn rust_lifetimes_are_not_strings() {
        let code = "fn f<'a>(x: &'a str) -> &'a str { x }";
        let html = highlight("rust", code);
        assert_eq!(text_of(&html), code);
        assert!(!html.contains("tok-str"), "{html}");
    }

    #[test]
    fn python_triple_quotes_span_lines() {
        let code = "x = \"\"\"a\nb\"\"\"\ny = 1\n";
        let html = highlight("python", code);
        assert_eq!(text_of(&html), code);
        assert!(html.contains("tok-str"), "{html}");
    }

    #[test]
    fn html_escapes_and_marks_tags() {
        let code = "<div class=\"x\">a &amp; b</div>";
        let html = highlight("html", code);
        assert!(html.contains("tok-tag"), "{html}");
        assert!(html.contains("tok-attr"), "{html}");
        assert!(html.contains("tok-str"), "{html}");
        assert_eq!(text_of(&html), code);
    }

    #[test]
    fn unknown_language_is_plain_but_escaped() {
        let html = render_block("mystery", "<a> & b");
        assert_eq!(
            html,
            "<pre class=\"mx-code\" data-lang=\"mystery\"><code class=\"language-mystery\">&lt;a&gt; &amp; b</code></pre>\n"
        );
    }

    #[test]
    fn unicode_text_is_preserved() {
        let code = "// یادداشت\nlet نام = 1;\n";
        let html = highlight("rust", code);
        assert_eq!(text_of(&html), code);
    }
}
