//! Import pipeline for uploaded documents (PDF, Word, PowerPoint, spreadsheets,
//! EPUB, HTML, …) built on `anymd-core`.
//!
//! Imported files are converted locally with anymd. A PDF whose pages are
//! scanned images has no selectable text, so it is rejected as not
//! markdownable instead of being passed on as empty Markdown.

use std::path::{Path, PathBuf};

use anymd_core::document::{OpenBytesOptions, open_bytes};
use serde::Serialize;

/// File extensions offered by the import file picker.
pub const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "docx", "docm", "dotx", "pptx", "pptm", "ppsx", "xlsx", "xlsm", "xltx", "xls", "ods",
    "csv", "tsv", "epub", "html", "htm", "xhtml", "txt", "md", "markdown", "mdown",
];

/// Whether `path` has an extension the document import pipeline accepts.
pub fn is_document(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            DOCUMENT_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

/// One uploaded document converted to Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDocument {
    /// File name of the uploaded document.
    pub name: String,
    /// Format reported by anymd (`pdf`, `docx`, `pptx`, `xlsx`, …).
    pub format: String,
    /// Title anymd found in the document, when there is one.
    pub title: Option<String>,
    /// Number of pages/sections/slides anymd converted.
    pub units: usize,
    /// Converted Markdown, including anymd's front-matter header and page markers.
    pub markdown: String,
}

/// A file that could not be imported, with the reason shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectedDocument {
    pub name: String,
    pub reason: String,
}

/// Result of converting one or more picked/dropped documents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub documents: Vec<ImportedDocument>,
    pub rejected: Vec<RejectedDocument>,
}

/// Converts every path, collecting the ones that are not markdownable instead
/// of aborting the whole batch.
pub fn convert_paths(paths: &[PathBuf]) -> ImportOutcome {
    let mut outcome = ImportOutcome::default();
    for path in paths {
        let name = display_name(path);
        match convert_file(path) {
            Ok(document) => outcome.documents.push(document),
            Err(reason) => outcome.rejected.push(RejectedDocument { name, reason }),
        }
    }
    outcome
}

/// Validates and converts one file from disk.
pub fn convert_file(path: &Path) -> Result<ImportedDocument, String> {
    let name = display_name(path);
    if !is_document(path) {
        return Err("unsupported document type".to_string());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("could not read file: {error}"))?;
    convert_bytes(&name, &bytes)
}

/// Validates and converts document bytes. A document is markdownable when anymd
/// extracts selectable text from it and, for PDFs, no page is an image-only
/// scan.
pub fn convert_bytes(name: &str, bytes: &[u8]) -> Result<ImportedDocument, String> {
    let opened = open_bytes(
        bytes,
        &OpenBytesOptions {
            filename: Some(name.to_string()),
            ..OpenBytesOptions::default()
        },
    )
    .map_err(|error| error.to_string())?;

    if !opened.scanned_pages.is_empty() {
        return Err(scanned_pages_error(&opened.scanned_pages));
    }

    let has_text = opened
        .units
        .iter()
        .any(|unit| unit.markdown.chars().any(char::is_alphanumeric));
    if !has_text {
        return Err("not markdownable: no selectable text was found".to_string());
    }

    let markdown = opened.render_markdown(name);
    if !markdown.chars().any(char::is_alphanumeric) {
        return Err("not markdownable: no selectable text was found".to_string());
    }

    Ok(ImportedDocument {
        name: name.to_string(),
        format: opened.format.to_string(),
        title: opened.title,
        units: opened.units.len(),
        markdown,
    })
}

fn scanned_pages_error(pages: &[u32]) -> String {
    let (label, verb) = if pages.len() == 1 {
        ("page", "is")
    } else {
        ("pages", "are")
    };
    format!(
        "not markdownable: scanned {label} {} {verb} image-only with no selectable text; run OCR first or upload a text-based copy",
        page_ranges(pages)
    )
}

fn page_ranges(pages: &[u32]) -> String {
    let mut sorted: Vec<u32> = pages.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < sorted.len() {
        let start = sorted[index];
        let mut end = start;
        while index + 1 < sorted.len() && sorted[index + 1] == end + 1 {
            index += 1;
            end = sorted[index];
        }
        if start == end {
            ranges.push(start.to_string());
        } else {
            ranges.push(format!("{start}–{end}"));
        }
        index += 1;
    }
    ranges.join(", ")
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_document_extensions() {
        assert!(is_document(Path::new("paper.PDF")));
        assert!(is_document(Path::new("notes.docx")));
        assert!(is_document(Path::new("slides.pptx")));
        assert!(is_document(Path::new("sheet.xlsx")));
        assert!(is_document(Path::new("book.epub")));
        assert!(!is_document(Path::new("image.png")));
        assert!(!is_document(Path::new("archive.zip")));
        assert!(!is_document(Path::new("README")));
    }

    #[test]
    fn converts_text_documents_to_markdown() {
        let converted = convert_bytes(
            "lecture.txt",
            b"# Groups\n\n**Theorem 1.** Every group of prime order is cyclic.\n",
        )
        .unwrap();
        assert_eq!(converted.format, "text");
        assert!(converted.markdown.contains("prime order is cyclic"));
        assert_eq!(converted.name, "lecture.txt");
        assert!(converted.units >= 1);
    }

    #[test]
    fn rejects_documents_without_selectable_text() {
        let error = convert_bytes("blank.txt", b"   \n\n").unwrap_err();
        assert!(error.contains("not markdownable"), "{error}");
        assert!(error.contains("no selectable text"), "{error}");
    }

    #[test]
    fn rejects_unrecognized_bytes() {
        let error = convert_bytes("mystery.pdf", b"not a pdf at all").unwrap_err();
        assert!(!error.is_empty());
    }

    #[test]
    fn scanned_pages_error_lists_ranges() {
        let error = scanned_pages_error(&[1, 2, 3, 7]);
        assert!(
            error.contains("scanned pages 1–3, 7 are image-only"),
            "{error}"
        );
        assert!(error.contains("not markdownable"), "{error}");

        let single = scanned_pages_error(&[4]);
        assert!(single.contains("scanned page 4 is image-only"), "{single}");
    }

    #[test]
    fn convert_paths_reports_rejected_files_beside_valid_ones() {
        let dir = std::env::temp_dir().join(format!("mathia-import-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let valid = dir.join("valid.txt");
        let empty = dir.join("empty.txt");
        std::fs::write(
            &valid,
            "**Theorem 1.** Every group of prime order is cyclic.\n",
        )
        .unwrap();
        std::fs::write(&empty, "   \n").unwrap();

        let outcome = convert_paths(&[valid, empty]);
        assert_eq!(outcome.documents.len(), 1);
        assert_eq!(outcome.documents[0].name, "valid.txt");
        assert_eq!(outcome.rejected.len(), 1);
        assert_eq!(outcome.rejected[0].name, "empty.txt");
        assert!(outcome.rejected[0].reason.contains("not markdownable"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
