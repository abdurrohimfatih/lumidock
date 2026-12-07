//! What a Quick Look shows of a file, apart from the picture the shell makes of it: its text if
//! it is text, and the two lines that name it. Reads the disk; no windows.

use std::io::Read;
use std::path::Path;

/// How much of a file is read for its text.
const READ: usize = 8 * 1024;
/// How much of that is shown: characters and lines.
const MAX_CHARS: usize = 3000;
const MAX_LINES: usize = 40;

/// Extensions whose files are text.
const TEXT: &[&str] = &[
    "txt",
    "md",
    "markdown",
    "log",
    "json",
    "toml",
    "yaml",
    "yml",
    "ini",
    "cfg",
    "conf",
    "csv",
    "tsv",
    "xml",
    "html",
    "htm",
    "css",
    "js",
    "mjs",
    "ts",
    "jsx",
    "tsx",
    "rs",
    "py",
    "go",
    "java",
    "kt",
    "c",
    "h",
    "cpp",
    "hpp",
    "cs",
    "swift",
    "rb",
    "php",
    "lua",
    "sql",
    "sh",
    "ps1",
    "psm1",
    "cmd",
    "bat",
    "gitignore",
    "env",
    "properties",
    "tex",
    "srt",
    "vtt",
    "reg",
];

/// Extensions that are not text however they begin, or whose own picture is what to show.
const NOT_TEXT: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff", "heic", "svg", "psd", "pdf",
    "mp4", "mkv", "mov", "avi", "webm", "wmv", "mp3", "flac", "wav", "m4a", "ogg", "docx", "doc",
    "xlsx", "xls", "pptx", "ppt", "odt", "ods", "exe", "dll", "msi", "lnk", "zip", "rar", "7z",
    "iso", "gz", "tar", "bin", "dat", "ttf", "otf", "woff",
];

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The text a file begins with, for a preview: `None` for a folder, an empty file, a file that is
/// known not to be text, or one of an unknown kind that does not look like text (a zero byte, or
/// bytes that are not UTF-8).
pub fn read_text(path: &Path) -> Option<String> {
    let ext = extension(path);
    if NOT_TEXT.contains(&ext.as_str()) || path.is_dir() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(READ as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() {
        return None;
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let known = TEXT.contains(&ext.as_str());
    // Of a kind not known, only what plainly is text. The read may have cut a letter in two
    // at its end, which is not a reason to say it is not text.
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(e) if e.error_len().is_none() => {
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()
        }
        Err(_) if known => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => return None,
    };
    if !known && text.contains('\0') {
        return None;
    }
    let shown = shorten(&text);
    (!shown.trim().is_empty()).then_some(shown)
}

/// The first [`MAX_LINES`] lines, and [`MAX_CHARS`] characters of those; tabs as spaces.
fn shorten(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take(MAX_LINES).collect();
    let joined = lines.join("\n").replace('\t', "    ").replace('\r', "");
    joined.chars().take(MAX_CHARS).collect()
}

/// `532 B`, `1.4 KB`, `2.3 MB`, `1.1 GB`, as Explorer says them (1024 to the step).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The name and the line under it: `Folder`, or `PNG file · 1.4 MB`.
pub fn describe(path: &Path) -> (String, String) {
    let name = path
        .file_name()
        .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned();
    let meta = std::fs::metadata(path).ok();
    let detail = if meta.as_ref().is_some_and(|m| m.is_dir()) {
        "Folder".to_string()
    } else {
        let ext = extension(path).to_uppercase();
        let kind = if ext.is_empty() {
            "File".to_string()
        } else {
            format!("{ext} file")
        };
        match meta {
            Some(m) => format!("{kind} \u{00B7} {}", human_size(m.len())),
            None => kind,
        }
    };
    (name, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("lumidock-quicklook-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_text_file_gives_its_beginning() {
        let dir = Scratch::new("text");
        let path = dir.file("notes.txt", b"first line\r\nsecond\tline\r\n");
        assert_eq!(
            read_text(&path).as_deref(),
            Some("first line\nsecond    line")
        );
    }

    #[test]
    fn a_byte_order_mark_is_not_shown() {
        let dir = Scratch::new("bom");
        let path = dir.file("a.md", b"\xEF\xBB\xBF# Title");
        assert_eq!(read_text(&path).as_deref(), Some("# Title"));
    }

    #[test]
    fn only_so_many_lines_and_characters_are_kept() {
        let dir = Scratch::new("long");
        let many = (0..100).map(|i| format!("line {i}\n")).collect::<String>();
        let path = dir.file("many.log", many.as_bytes());
        let shown = read_text(&path).unwrap();
        assert_eq!(shown.lines().count(), MAX_LINES);
        assert!(shown.starts_with("line 0\n"));
        let wide = dir.file("wide.txt", "x".repeat(READ).as_bytes());
        assert_eq!(read_text(&wide).unwrap().chars().count(), MAX_CHARS);
    }

    #[test]
    fn what_is_not_text_gives_none() {
        let dir = Scratch::new("binary");
        // A name that says picture, or program, or archive is believed even if it looks like text.
        assert_eq!(read_text(&dir.file("fake.png", b"hello")), None);
        assert_eq!(read_text(&dir.file("tool.exe", b"hello")), None);
        // Of an unknown kind, a zero byte or bytes that are not UTF-8 say it is not text.
        assert_eq!(read_text(&dir.file("blob.xyz", b"ab\0cd")), None);
        assert_eq!(
            read_text(&dir.file("blob2.xyz", &[0xFF, 0xFE, 0xFD, 0x80])),
            None
        );
        // Empty, or only white space.
        assert_eq!(read_text(&dir.file("empty.txt", b"")), None);
        assert_eq!(read_text(&dir.file("blank.txt", b" \n\t\n")), None);
        // A folder.
        assert_eq!(read_text(&dir.0), None);
        assert_eq!(read_text(&dir.0.join("missing.txt")), None);
    }

    #[test]
    fn a_file_of_an_unknown_kind_that_is_plainly_text_is_shown() {
        let dir = Scratch::new("unknown");
        assert_eq!(
            read_text(&dir.file("README", b"just words")).as_deref(),
            Some("just words")
        );
        assert_eq!(
            read_text(&dir.file("data.weird", b"key=value")).as_deref(),
            Some("key=value")
        );
    }

    #[test]
    fn a_letter_cut_in_two_at_the_end_of_the_read_does_not_make_it_binary() {
        let dir = Scratch::new("cut");
        // "é" is two bytes; the read stops in the middle of the last one.
        let mut bytes = "a".repeat(READ - 1).into_bytes();
        bytes.extend_from_slice("é".as_bytes());
        let path = dir.file("cut.xyz", &bytes);
        let shown = read_text(&path).unwrap();
        assert!(shown.starts_with("aaa"));
    }

    #[test]
    fn sizes_read_as_explorer_says_them() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(532), "532 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(2_411_724), "2.3 MB");
        assert_eq!(human_size(200 * 1024), "200 KB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn a_file_is_named_with_its_kind_and_size() {
        let dir = Scratch::new("describe");
        let png = dir.file("photo.PNG", &[0u8; 2048]);
        assert_eq!(
            describe(&png),
            (
                "photo.PNG".to_string(),
                "PNG file \u{00B7} 2.0 KB".to_string()
            )
        );
        let bare = dir.file("Makefile", b"all:");
        assert_eq!(describe(&bare).1, "File \u{00B7} 4 B");
        assert_eq!(describe(&dir.0).1, "Folder");
        assert_eq!(describe(&dir.0.join("gone.txt")).1, "TXT file");
    }
}
