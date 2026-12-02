//! The paths of documents and the URIs of paths (`pathFor`, `uriFor`,
//! `pathOf`, `uriOf`, `sameFileSystem` of serve.ts).
//!
//! Paths are those of `path.posix`, as the loader's are: the paths of
//! Windows (a drive, backslashes, a UNC host) are not ported.

use encantis_compiler::loader::resolve;
use url::Url;

/// JavaScript's `decodeURIComponent`: None where it throws
pub fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// JavaScript's `encodeURIComponent`
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `url.host`: the host, with the port where one is written
fn host(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        (None, _) => String::new(),
    }
}

// The path the loader names a document's file by: a file's path (pathOf),
// or for a document of another file system (a web editor's, vscode-vfs://),
// the path of its URI, where the URI has one. Null for a document of no
// file (untitled:).
pub fn path_for(uri: &str) -> Option<String> {
    if uri.starts_with("file:") {
        return path_of(uri);
    }
    let url = Url::parse(uri).ok()?;
    if !url.path().starts_with('/') {
        return None;
    }
    Some(resolve("/", &decode_uri_component(url.path())?))
}

// The URI of a path the loader made, on the file system of a document.
// None where the document's URI is none (TypeScript throws).
pub fn uri_for(path: &str, near: &str) -> Option<String> {
    if near.starts_with("file:") {
        return Some(uri_of(path));
    }
    let url = Url::parse(near).ok()?;
    let encoded: Vec<String> = path.split('/').map(encode_uri_component).collect();
    Some(format!("{}://{}{}", url.scheme(), host(&url), encoded.join("/")))
}

// Whether two documents are on one file system: of the same scheme and host
pub fn same_file_system(a: &str, b: &str) -> bool {
    if a.starts_with("file:") || b.starts_with("file:") {
        return a.starts_with("file:") && b.starts_with("file:");
    }
    match (Url::parse(a), Url::parse(b)) {
        (Ok(x), Ok(y)) => x.scheme() == y.scheme() && host(&x) == host(&y),
        _ => false,
    }
}

// The path of the file a file: URI names, as the loader names that file
// (path.resolve), or null for a document that is no file. Compared with the
// paths the loader asks for and names modules by, it is the same string for
// the same file. A URI with a host is no file here.
pub fn path_of(uri: &str) -> Option<String> {
    if !uri.starts_with("file://") {
        return None;
    }
    let url = Url::parse(uri).ok()?;
    let path = decode_uri_component(url.path())?;
    let host = host(&url);
    if !host.is_empty() && host != "localhost" {
        return None;
    }
    Some(resolve("/", &path))
}

// The file: URI of a path the loader made, each part of it encoded (a # or
// a ? is part of a name, not the start of a fragment or a query)
pub fn uri_of(path: &str) -> String {
    let drive = |part: &str| part.len() == 2 && part.as_bytes()[0].is_ascii_alphabetic() && part.as_bytes()[1] == b':';
    let encoded: Vec<String> = path.split('/').map(|part| if drive(part) { part.to_string() } else { encode_uri_component(part) }).collect();
    format!("file://{}{}", if path.starts_with('/') { "" } else { "/" }, encoded.join("/"))
}

/// `new URL(relative, base).href`
pub fn join(base: &str, relative: &str) -> Option<String> {
    Url::parse(base).ok()?.join(relative).ok().map(|url| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // serve.test.ts and editing.test.ts, `paths` being path.posix
    #[test]
    fn paths_and_uris() {
        assert_eq!(path_of("file:///home/me/a%20b.ents").as_deref(), Some("/home/me/a b.ents"));
        assert_eq!(path_of("file://localhost/home/a.ents").as_deref(), Some("/home/a.ents"));
        assert_eq!(path_of("file://server/share/a.ents"), None);
        assert_eq!(path_of("untitled:Untitled-1"), None);
        assert_eq!(uri_of("/home/me/a b#1?.ents"), "file:///home/me/a%20b%231%3F.ents");
        assert_eq!(path_for("vscode-vfs://github/o/r/src/a%20b.ents").as_deref(), Some("/o/r/src/a b.ents"));
        assert_eq!(path_for("untitled:Untitled-1"), None);
        assert_eq!(uri_for("/o/r/src/a b.ents", "vscode-vfs://github/o/r/x.ents").as_deref(), Some("vscode-vfs://github/o/r/src/a%20b.ents"));
        assert!(same_file_system("vscode-vfs://github/o/r/a.ents", "vscode-vfs://github/o/r/b.ents"));
        assert!(!same_file_system("vscode-vfs://github/o/r/a.ents", "file:///o/r/b.ents"));
        assert!(!same_file_system("vscode-vfs://github/o/r/a.ents", "vscode-vfs://gitlab/o/r/b.ents"));
        assert_eq!(join("file:///ws/src/main.ents", "../lib/text.ents").as_deref(), Some("file:///ws/lib/text.ents"));
    }
}
