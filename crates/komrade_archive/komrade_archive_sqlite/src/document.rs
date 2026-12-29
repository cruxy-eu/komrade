//! What every document that the archive keeps has in common.

/// Where a document is wrong. What the parser says of it can repeat what stands there.
pub(crate) fn place_of(error: &serde_json::Error) -> String {
    let what = match error.classify() {
        serde_json::error::Category::Io => "not written",
        serde_json::error::Category::Syntax => "no JSON",
        serde_json::error::Category::Data => "a value of another kind",
        serde_json::error::Category::Eof => "cut off",
    };
    format!("{what} at line {} column {}", error.line(), error.column())
}
