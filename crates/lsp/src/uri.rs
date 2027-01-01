//! The URIs of files. A file is known by its URI: the server has no paths
//! and no file system.

/// The URI of the file an import names in a document, or none where the
/// document lies in no folder (`untitled:Untitled-1`). A `#` or a `?` in the
/// path is part of a name.
pub fn imported(document: &str, path: &str) -> Option<String> {
    let after = document.find("://")? + 3;
    let root = after + document[after..].find('/')?;
    let own = document[root + 1..].split(['?', '#']).next()?;
    let mut parts: Vec<String> = own.split('/').map(String::from).collect();
    parts.pop();
    if path.starts_with('/') {
        parts.clear();
    }
    let ending = if path.ends_with(".ents") { "" } else { ".ents" };
    for part in format!("{path}{ending}").split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(encoded(name)),
        }
    }
    Some(format!("{}/{}", &document[..root], parts.join("/")))
}

/// The path that a URI ends in, as it is not encoded, and what is before it:
/// the scheme and the place the path is at.
pub fn path(uri: &str) -> Option<(&str, String)> {
    let after = uri.find("://")? + 3;
    let (root, path) = uri.split_at(after + uri[after..].find('/')?);
    Some((root, decoded(path.split(['?', '#']).next()?)))
}

/// The URI of a path.
pub fn at(root: &str, path: &str) -> String {
    root.to_string() + &path.split('/').map(encoded).collect::<Vec<_>>().join("/")
}

/// A name as a part of a URI's path.
pub fn encoded(name: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@".contains(&b);
    name.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A URI with what is encoded in it written out: clients encode more or
/// less of a path (VS Code the colon of a drive), and it is one file.
pub fn decoded(uri: &str) -> String {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = uri.get(i + 1..i + 3).filter(|_| bytes[i] == b'%').and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_is_found_beside_its_document() {
        let found = |document: &str, path: &str| imported(document, path).unwrap_or_default();
        assert_eq!(found("file:///a/b/main.ents", "./lib"), "file:///a/b/lib.ents");
        assert_eq!(found("file:///a/b/main.ents", "../c/x.ents"), "file:///a/c/x.ents");
        assert_eq!(found("file:///a/main.ents", "/lib/x"), "file:///lib/x.ents");
        assert_eq!(found("file:///c%3A/my%20dir/main.ents", "./a #1?"), "file:///c%3A/my%20dir/a%20%231%3F.ents");
        assert_eq!(found("vscode-vfs://github/o/r/main.ents?x", "./lib"), "vscode-vfs://github/o/r/lib.ents");
        assert_eq!(found("untitled:Untitled-1", "./lib"), "");
    }

    #[test]
    fn a_file_has_one_name() {
        assert_eq!(decoded("file:///c%3A/my%20dir/%C3%A9.ents"), "file:///c:/my dir/é.ents");
        assert_eq!(decoded("50%/%zz%"), "50%/%zz%");
        assert_eq!(decoded(&encoded("a #1?%.ents")), "a #1?%.ents");
        assert_eq!(path("file:///my%20dir/a%23.ents?x"), Some(("file://", "/my dir/a#.ents".to_string())));
        assert_eq!(at("file://", "/my dir/a#.ents"), "file:///my%20dir/a%23.ents");
        assert_eq!(path("untitled:Untitled-1"), None);
    }
}
