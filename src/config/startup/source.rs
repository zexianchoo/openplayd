//! CLI-only file discovery. Never interpret process or activation switches here.
use super::Invalid;
use std::{
    env, fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

pub(super) struct Sources {
    pub home: Option<PathBuf>,
    pub variable: Option<PathBuf>,
}

impl Sources {
    pub fn system() -> Self {
        let path = |key| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = path("XDG_CONFIG_HOMEDIR")
            .or_else(|| path("HOME"))
            .or_else(env::home_dir)
            .filter(|p| !p.as_os_str().is_empty());
        Self {
            home,
            variable: path("UXPLAYRC"),
        }
    }

    pub fn load(&self, explicit: Option<&str>) -> Result<String, Invalid> {
        if let Some(path) = explicit {
            return read(Path::new(path))?.ok_or(Invalid::File);
        }
        let home = self
            .home
            .iter()
            .flat_map(|h| [h.join(".uxplayrc"), h.join(".config/uxplayrc")]);
        for path in self.variable.iter().cloned().chain(home) {
            if let Some(text) = read(&path)? {
                return Ok(text);
            }
        }
        Ok(String::new())
    }
}

const MAX_FILE: u64 = 65536;

fn read(path: &Path) -> Result<Option<String>, Invalid> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= MAX_FILE => (),
        _ => return Err(Invalid::File),
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use nix::fcntl::OFlag;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits());
    }
    let file = options.open(path).map_err(|_| Invalid::File)?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(Invalid::File);
    }
    let mut text = String::new();
    file.take(MAX_FILE + 1)
        .read_to_string(&mut text)
        .map_err(|_| Invalid::File)?;
    if text.len() as u64 > MAX_FILE {
        return Err(Invalid::File);
    }
    Ok(Some(text))
}

/// Split at whitespace outside matching quotes. No escapes, interpolation,
/// continuation lines, shell or in-file includes.
pub(super) fn line(mut input: &str) -> Result<Vec<&str>, Invalid> {
    input = input.trim_start();
    if input.starts_with('#') {
        return Ok(Vec::new());
    }
    let mut words = Vec::new();
    while !input.is_empty() {
        if words.len() == 3 {
            return Err(Invalid::Option);
        }
        let word;
        match input.as_bytes()[0] {
            b @ (b'\'' | b'"') if !words.is_empty() => {
                let rest = &input[1..];
                let end = rest.find(char::from(b)).ok_or(Invalid::Option)?;
                word = &rest[..end];
                input = &rest[end + 1..];
                if !input.is_empty() && !input.starts_with(char::is_whitespace) {
                    return Err(Invalid::Option);
                }
            }
            _ => {
                let end = input.find(char::is_whitespace).unwrap_or(input.len());
                (word, input) = input.split_at(end);
                if word.contains(['\'', '"']) {
                    return Err(Invalid::Option);
                }
            }
        }
        if word.starts_with('-') || !super::valid_word(word) {
            return Err(Invalid::Option);
        }
        words.push(word);
        input = input.trim_start();
    }
    Ok(words)
}
