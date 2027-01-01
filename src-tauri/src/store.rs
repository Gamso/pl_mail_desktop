//! What is kept between launches: the settings file and the app password.

use std::{fs, io, io::Write, path::Path};

use tauri::Url;

const KEYRING_SERVICE: &str = "plmail-client";
const KEYRING_USER: &str = "app-password";

/// Writes a file so that it holds either the old content or the new one, never half of it: a
/// power cut while the settings are saved must not lose them.
pub fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let draft = path.with_extension("tmp");
    let mut file = fs::File::create(&draft)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&draft, path)
}

/// Reads a JSON file. `None` when there is none, or when it makes no sense: it is then put aside
/// under another name, since the next save would write over it.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(e) => {
            log::error!("could not read {}: {e}", path.display());
            return None;
        }
    };
    serde_json::from_str(&text)
        .inspect_err(|e| {
            let aside = path.with_extension("invalid.json");
            log::error!(
                "{} is damaged ({e}); kept as {}",
                path.display(),
                aside.display()
            );
            let _ = fs::copy(path, aside);
        })
        .ok()
}

fn entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
}

/// The app password in the Windows credential store: `Ok(None)` when there is none, an error when
/// the store cannot be read right now.
pub fn read_password() -> keyring::Result<Option<String>> {
    match entry()?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn save_password(password: &str) -> keyring::Result<()> {
    entry()?.set_password(password)
}

/// May the password saved for `old` be sent to `new` without asking for it again? Only to the same
/// machine, and never in clear when it was encrypted so far.
pub fn same_server(old: &str, new: &str) -> bool {
    let (Ok(old), Ok(new)) = (Url::parse(old), Url::parse(new)) else {
        return false;
    };
    old.host_str().is_some()
        && old.host_str() == new.host_str()
        && (new.scheme() == "https" || old.scheme() == new.scheme())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for each test, gone at the end.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("plmail-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_saved_file_replaces_the_old_one_whole() {
        let folder = Folder::new("whole");
        let path = folder.0.join("settings.json");
        write_whole(&path, "[1, 2, 3]").unwrap();
        write_whole(&path, "[4]").unwrap();
        assert_eq!(read_json::<Vec<u8>>(&path), Some(vec![4]));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1, "no draft left");
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let folder = Folder::new("damaged");
        let path = folder.0.join("settings.json");
        assert_eq!(read_json::<Vec<u8>>(&path), None, "no file yet");
        write_whole(&path, "[1, 2").unwrap();
        assert_eq!(read_json::<Vec<u8>>(&path), None);
        let aside = folder.0.join("settings.invalid.json");
        assert_eq!(fs::read_to_string(aside).unwrap(), "[1, 2");
    }

    #[test]
    fn the_password_only_goes_to_the_server_it_was_made_for() {
        let old = "https://mail.example.com";
        assert!(same_server(old, "https://mail.example.com"));
        assert!(same_server(old, "https://MAIL.example.com:8443"));
        assert!(same_server("http://mail.lan", "https://mail.lan"));
        assert!(!same_server(old, "http://mail.example.com"));
        assert!(!same_server(old, "https://mail.example.org"));
        assert!(!same_server(old, "https://mail.example.com.evil.net"));
        assert!(!same_server("", "https://mail.example.com"));
    }
}
