use globset::{Glob, GlobSetBuilder};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use std::{
    mem,
    path::{Path, PathBuf},
};
use url::Url;

#[derive(Debug, Clone)]
pub struct GlobRule {
    include: globset::GlobSet,
    exclude: globset::GlobSet,
}

impl GlobRule {
    pub fn new(
        include: impl IntoIterator<Item = impl AsRef<str>>,
        exclude: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, anyhow::Error> {
        let mut inc = GlobSetBuilder::new();
        for glob in include {
            inc.add(Glob::new(glob.as_ref())?);
        }

        let mut exc = GlobSetBuilder::new();
        for glob in exclude {
            exc.add(Glob::new(glob.as_ref())?);
        }

        Ok(Self {
            include: inc.build()?,
            exclude: exc.build()?,
        })
    }

    pub fn is_match(&self, text: impl AsRef<Path>) -> bool {
        if !self.include.is_match(text.as_ref()) {
            return false;
        }

        !self.exclude.is_match(text.as_ref())
    }
}

pub trait Normalize {
    /// Normalizing in the context of this library means the following:
    ///
    /// - replace `\` with `/` in paths on Windows
    /// - use the same percent-encoding in all file URLs, and
    ///   use lowercase drive letters, so that URLs of a file are equal
    #[must_use]
    fn normalize(self) -> Self;
}

impl Normalize for PathBuf {
    fn normalize(self) -> Self {
        // In WASM the environment has to provide paths with `/`.
        if !cfg!(windows) {
            return self;
        }

        match self.to_str() {
            Some(s) => s.replace('\\', "/").into(),
            None => self,
        }
    }
}

impl Normalize for Vec<PathBuf> {
    fn normalize(mut self) -> Self {
        for p in &mut self {
            *p = mem::take(p).normalize();
        }
        self
    }
}

impl Normalize for Url {
    fn normalize(self) -> Self {
        if self.scheme() != "file" {
            return self;
        }

        let mut path = match percent_decode_str(self.path()).decode_utf8() {
            Ok(path) => path.into_owned(),
            Err(_) => return self,
        };

        // /C:/foo
        if let [b'/', drive, b':', ..] = path.as_bytes() {
            if drive.is_ascii_alphabetic() {
                let drive = drive.to_ascii_lowercase() as char;
                path = format!("/{drive}{}", path[2..].replace('\\', "/"));
            }
        }

        let host = self.host_str().unwrap_or_default();

        // It has to be encoded again, otherwise some characters would have
        // a different meaning, and the result would change if it is normalized twice.
        Url::parse(&format!("file://{host}{}", encode_path(&path))).unwrap_or(self)
    }
}

/// Create an URL for an absolute path with `/` separators.
///
/// It also supports Windows paths on every platform, as it is
/// not known during compilation in case of WASM.
#[must_use]
pub fn file_url(path: &Path) -> Option<Url> {
    let path = encode_path(path.to_str()?);

    if path.starts_with("//") {
        // A Windows network path.
        Url::parse(&format!("file:{path}")).ok()
    } else if path.starts_with('/') {
        Url::parse(&format!("file://{path}")).ok()
    } else {
        Url::parse(&format!("file:///{path}")).ok()
    }
}

fn encode_path(path: &str) -> String {
    const ENCODED: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'`')
        .add(b'{')
        .add(b'}')
        .add(b'\\');

    utf8_percent_encode(path, ENCODED).to_string()
}

/// Escape special characters in glob patterns.
#[must_use]
pub fn escape_glob(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());

    for c in path.chars() {
        // Not all of them are special in every implementation.
        if matches!(
            c,
            '*' | '?' | '[' | ']' | '{' | '}' | '(' | ')' | '!' | '+' | '@' | '|'
        ) {
            escaped.extend(['[', c, ']']);
        } else if c == '\\' {
            // Twice, as it escapes the next character in some implementations.
            escaped.push_str(r"[\\]");
        } else {
            escaped.push(c);
        }
    }

    // This would negate the class.
    escaped.replace("[!]", "!")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn file_urls() {
        for (path, expected) in [
            ("/home/a b/c.rhai", "file:///home/a%20b/c.rhai"),
            ("/a#b/c?d/100%25.rhai", "file:///a%23b/c%3Fd/100%2525.rhai"),
            ("C:/Users/me/a.rhai", "file:///C:/Users/me/a.rhai"),
            ("//server/share/a.rhai", "file://server/share/a.rhai"),
        ] {
            let url = file_url(Path::new(path)).unwrap();
            assert_eq!(url.as_str(), expected);
        }
    }

    #[test]
    fn normalized_urls() {
        let expected = url("file:///c:/a b/c.rhai").normalize();

        for s in [
            "file:///c%3A/a%20b/c.rhai",
            "file:///C:/a%20b/c.rhai",
            "file:///C%3A/a b/c.rhai",
        ] {
            assert_eq!(url(s).normalize(), expected, "{s}");
        }

        for s in [
            "file:///a%23b/c%3Fd/100%2525",
            "file://server/a%20b",
            "file:///",
        ] {
            let normalized = url(s).normalize();
            assert_eq!(normalized.as_str(), s);
            assert_eq!(normalized.clone().normalize(), normalized);
        }
    }

    #[test]
    fn escaped_globs() {
        for path in ["/a [b] (c) {d}/e!f+g@h", "/a*b?"] {
            let rule =
                GlobRule::new([format!("{}/**/*.rhai", escape_glob(path))], [""; 0]).unwrap();
            assert!(rule.is_match(format!("{path}/x/y.rhai")), "{path}");
            assert!(!rule.is_match("/a bb/y.rhai"));
        }
    }

    // It is a separator on Windows, and replaced before patterns are created.
    #[cfg(not(windows))]
    #[test]
    fn escaped_backslashes() {
        let rule = GlobRule::new([format!("{}/*", escape_glob(r"/a\b \[c]"))], [""; 0]).unwrap();
        assert!(rule.is_match(r"/a\b \[c]/y.rhai"));
        assert!(!rule.is_match("/ab [c]/y.rhai"));
    }
}
