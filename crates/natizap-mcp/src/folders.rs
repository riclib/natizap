//! The folders agents may send files from, kept in `mcp.conf` beside what
//! they may do, as `send_from=<folder>` lines.

use std::fmt::Write as _;
use std::path::PathBuf;

/// The key of each folder's line.
const KEY: &str = "send_from";

/// The folders agents may send files from. A file outside all of them is
/// refused: an agent could otherwise send any file the user can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Folders(Vec<PathBuf>);

impl Default for Folders {
    /// The user's documents and downloads, where files people send live.
    fn default() -> Self {
        Self(
            [dirs::document_dir(), dirs::download_dir()]
                .into_iter()
                .flatten()
                .collect(),
        )
    }
}

impl Folders {
    /// Reads the file's `text`: every `send_from` line, a leading `~/`
    /// standing for the home folder. With none, the default folders.
    pub(crate) fn parse(text: &str) -> Self {
        let folders: Vec<PathBuf> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(key, _)| key.trim() == KEY)
            .map(|(_, value)| home_relative(value.trim()))
            .filter(|folder| !folder.as_os_str().is_empty())
            .collect();
        if folders.is_empty() {
            Self::default()
        } else {
            Self(folders)
        }
    }

    /// The file's lines for these folders, so they show in it to be edited.
    pub(crate) fn format(&self) -> String {
        self.0.iter().fold(String::new(), |mut text, folder| {
            // Writing to a String cannot fail.
            let _ = writeln!(text, "{KEY}={}", folder.display());
            text
        })
    }

    /// The file `asked` names, as it really is (links followed), when an
    /// agent may send it.
    ///
    /// Blocks on the file system; run it off the UI thread.
    ///
    /// # Errors
    ///
    /// Says why when there is no file there, it is not a file, or it is
    /// outside every folder agents may send from.
    pub(crate) fn admit(&self, asked: &str) -> Result<PathBuf, String> {
        let path = home_relative(asked);
        if !path.is_absolute() {
            return Err(format!("give the file's full path, not {asked}"));
        }
        let file = path.canonicalize().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => format!("there is no file at {asked}"),
            _ => format!("could not read {asked}: {error}"),
        })?;
        if !file.is_file() {
            return Err(format!("{asked} is not a file"));
        }
        // A folder is compared as it really is, so a link inside one
        // cannot lead out of it.
        let inside = self
            .0
            .iter()
            .filter_map(|folder| folder.canonicalize().ok())
            .any(|folder| file.starts_with(folder));
        if inside {
            Ok(file)
        } else {
            let folders: Vec<String> = self
                .0
                .iter()
                .map(|folder| folder.display().to_string())
                .collect();
            Err(format!(
                "natizap sends agents' files only from {}: {asked} is outside them \
                 (the user can add a folder as a send_from line in mcp.conf)",
                folders.join(", ")
            ))
        }
    }
}

/// `text` as a path, a leading `~/` standing for the home folder.
fn home_relative(text: &str) -> PathBuf {
    match (text.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(text),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// A fresh folder of the test's own under the system's temporary one,
    /// removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("natizap-mcp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(std::fs::create_dir_all(&dir).is_ok());
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn text(path: &Path) -> String {
        path.display().to_string()
    }

    #[test]
    fn reads_back_what_it_wrote_and_defaults_with_no_line() {
        let folders = Folders(vec![PathBuf::from("/srv/notes"), PathBuf::from("/tmp/out")]);
        assert_eq!(Folders::parse(&folders.format()), folders);
        assert_eq!(
            Folders::parse("agents=on\nsending=on\n"),
            Folders::default()
        );
    }

    #[test]
    fn admits_a_file_inside_a_folder_and_refuses_one_outside() {
        let (inside, outside) = (Scratch::new("inside"), Scratch::new("outside"));
        let (kept, other) = (
            inside.path().join("notes.pdf"),
            outside.path().join("key.pem"),
        );
        assert!(std::fs::write(&kept, b"%PDF").is_ok());
        assert!(std::fs::write(&other, b"secret").is_ok());
        let folders = Folders(vec![inside.path().to_owned()]);
        assert!(folders.admit(&text(&kept)).is_ok());
        let refused = folders.admit(&text(&other));
        assert!(
            refused.as_ref().is_err_and(|why| why.contains("outside")),
            "{refused:?}"
        );
    }

    #[test]
    fn refuses_a_missing_path_a_folder_and_a_relative_path() {
        let inside = Scratch::new("refusals");
        let folders = Folders(vec![inside.path().to_owned()]);
        let missing = folders.admit(&text(&inside.path().join("gone.pdf")));
        assert!(
            missing.as_ref().is_err_and(|why| why.contains("no file")),
            "{missing:?}"
        );
        let sub = inside.path().join("sub");
        assert!(std::fs::create_dir_all(&sub).is_ok());
        let folder = folders.admit(&text(&sub));
        assert!(
            folder.as_ref().is_err_and(|why| why.contains("not a file")),
            "{folder:?}"
        );
        let relative = folders.admit("notes.pdf");
        assert!(
            relative
                .as_ref()
                .is_err_and(|why| why.contains("full path")),
            "{relative:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_link_inside_a_folder_that_leads_out_of_it() {
        let (inside, outside) = (Scratch::new("link-in"), Scratch::new("link-out"));
        let secret = outside.path().join("key.pem");
        assert!(std::fs::write(&secret, b"secret").is_ok());
        let link = inside.path().join("innocent.pdf");
        assert!(std::os::unix::fs::symlink(&secret, &link).is_ok());
        let folders = Folders(vec![inside.path().to_owned()]);
        let refused = folders.admit(&text(&link));
        assert!(
            refused.as_ref().is_err_and(|why| why.contains("outside")),
            "{refused:?}"
        );
    }
}
