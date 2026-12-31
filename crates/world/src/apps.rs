//! Which applications there are, by the desktop entries they install.

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

/// An application that wants to be shown in menus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// Its file's name, less the extension.
    pub id: String,
    pub name: String,
    /// A few words on what it is.
    pub what: String,
    pub keywords: Vec<String>,
    /// The name of its icon, or the path to it.
    pub icon: Option<String>,
    /// The command that starts it: a program and its arguments.
    pub exec: Vec<String>,
    /// The directory to start it in, if it minds.
    pub dir: Option<PathBuf>,
    /// It needs a terminal around it.
    pub terminal: bool,
    /// What its windows call themselves, if it says.
    pub class: Option<String>,
}

impl Entry {
    /// Whether a window that calls itself this is probably one of its own.
    pub fn calls_itself(&self, app_id: &str) -> bool {
        let program = self.exec.first().and_then(|p| Path::new(p).file_name());
        let own = [self.class.as_deref(), Some(&self.id)];
        !app_id.is_empty()
            && (own.into_iter().flatten())
                .chain(program.and_then(|p| p.to_str()).filter(|_| !self.terminal))
                .any(|name| name.eq_ignore_ascii_case(app_id))
    }
}

/// Where applications say what they are, the most important first.
pub fn data_dirs() -> Vec<PathBuf> {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let own = set("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.or_else(|| Some(env::home_dir()?.join(".local/share")));
    let shared = set("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into());
    let all = own.into_iter().chain(env::split_paths(&shared));
    all.filter(|dir| dir.is_absolute()).collect()
}

/// The names under which entries may have a translation for you, the best
/// first: for `de_CH.UTF-8@euro` also `de_CH` and `de`.
pub fn languages() -> Vec<String> {
    let set = |name| env::var(name).ok().filter(|value| !value.is_empty());
    let all = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter();
    all.filter_map(set)
        .next()
        .map(|l| variants(&l))
        .unwrap_or_default()
}

fn variants(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let place = rest.split('.').next().unwrap_or(rest);
    let language = place.split('_').next().unwrap_or(place);
    let mut all = Vec::new();
    for base in [place, language] {
        all.extend(modifier.map(|modifier| format!("{base}@{modifier}")));
        all.push(base.to_owned());
    }
    all.dedup();
    all
}

/// Every application in these directories that wants to be shown, by name. Of
/// two with the same id the first counts, even if all it says is to hide it.
pub fn installed(dirs: &[PathBuf], languages: &[String]) -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        list(&dir.join("applications"), "", 0, &mut files);
        for (id, path) in files {
            if seen.insert(id.clone())
                && let Ok(text) = fs::read(&path)
            {
                let text = String::from_utf8_lossy(&text);
                found.extend(read(id, &text, &path, languages));
            }
        }
    }
    found.sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.id.clone()));
    found
}

/// The entries in a directory and those below it, whose names count as part
/// of the id.
fn list(dir: &Path, prefix: &str, depth: usize, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Some(id) = name.strip_suffix(".desktop") {
            files.push((format!("{prefix}{id}"), path));
        } else if depth < 4 && path.is_dir() {
            // Bounded, since symlinks can go in circles.
            list(&path, &format!("{prefix}{name}-"), depth + 1, files);
        }
    }
}

/// What an entry says, if it is an application to show.
fn read(id: String, text: &str, path: &Path, languages: &[String]) -> Option<Entry> {
    let lines = text.lines().map(str::trim);
    let own = lines
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    let pairs: Vec<(&str, &str)> = own
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim_end(), value.trim_start()))
        .collect();
    let raw = |key: &str| pairs.iter().find(|pair| pair.0 == key).map(|pair| pair.1);
    let translated = |key: &str| {
        let mut own = languages.iter().map(|l| format!("{key}[{l}]"));
        own.find_map(|key| raw(&key)).or_else(|| raw(key))
    };
    let filled = |value: Option<&str>| value.map(unescape).filter(|v| !v.is_empty());
    let yes = |key| raw(key) == Some("true");
    // We are no desktop that an entry could name.
    let elsewhere = raw("OnlyShowIn").is_some_and(|only| !only.is_empty());
    if raw("Type") != Some("Application") || yes("NoDisplay") || yes("Hidden") || elsewhere {
        return None;
    }
    if let Some(program) = filled(raw("TryExec"))
        && !on_path(&program)
    {
        return None;
    }
    let name = filled(translated("Name"))?;
    let icon = filled(translated("Icon"));
    let exec = command(&unescape(raw("Exec")?), &name, icon.as_deref(), path)?;
    let what = filled(translated("GenericName")).filter(|what| *what != name);
    let keywords = translated("Keywords").unwrap_or_default().split(';');
    Some(Entry {
        id,
        what: what
            .or_else(|| filled(translated("Comment")))
            .unwrap_or_default(),
        keywords: keywords.filter_map(|word| filled(Some(word))).collect(),
        icon,
        exec,
        dir: filled(raw("Path")).map(PathBuf::from),
        terminal: yes("Terminal"),
        class: filled(raw("StartupWMClass")),
        name,
    })
}

/// Whether there is a program by this name, or at this path.
fn on_path(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let paths = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&paths).any(|dir| dir.join(program).is_file())
}

fn unescape(value: &str) -> String {
    let mut plain = String::new();
    let mut chars = value.trim_end().chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => plain.push(' '),
            Some('n') => plain.push('\n'),
            Some('t') => plain.push('\t'),
            Some('r') => plain.push('\r'),
            Some('\\') => plain.push('\\'),
            // That was for whoever reads the value next.
            other => plain.extend(['\\'].into_iter().chain(other)),
        }
    }
    plain
}

/// Split the command into words, and fill in what stands for something. We
/// open no files with it, so what stands for those goes. `None` if it makes no
/// sense.
fn command(line: &str, name: &str, icon: Option<&str>, path: &Path) -> Option<Vec<String>> {
    let mut words = Vec::new();
    // The word so far, and whether it is one even if it is empty.
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' => word.push(chars.next()?),
            ' ' | '\t' | '\n' if !quoted => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            '%' => match chars.next()? {
                '%' => word.push('%'),
                'c' => word.push_str(name),
                'k' => word.push_str(&path.to_string_lossy()),
                'i' => {
                    if let Some(icon) = icon {
                        words.push("--icon".into());
                        word.push_str(icon);
                    }
                }
                _ => {}
            },
            c => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    let fine = !quoted && words.first().is_some_and(|program| !program.is_empty());
    fine.then_some(words)
}

/// The picture for an icon's name, the sharpest there is.
pub fn icon(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|path| path.is_file());
    }
    // Some give the file's name after all.
    let name = [".svg", ".png"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name);
    const SIZES: [&str; 11] = [
        "scalable", "512x512", "256x256", "192x192", "128x128", "96x96", "72x72", "64x64", "48x48",
        "36x36", "32x32",
    ];
    // Every application puts its own in the first. The second has some that
    // are shared.
    for theme in ["hicolor", "Adwaita"] {
        for size in SIZES {
            for dir in dirs {
                let dir = dir.join("icons").join(theme).join(size).join("apps");
                if let Some(found) = picture(&dir, name) {
                    return Some(found);
                }
            }
        }
    }
    dirs.iter()
        .find_map(|dir| picture(&dir.join("pixmaps"), name))
}

fn picture(dir: &Path, name: &str) -> Option<PathBuf> {
    let files = ["svg", "png"].map(|kind| dir.join(format!("{name}.{kind}")));
    files.into_iter().find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Option<Entry> {
        let text = format!("[Desktop Entry]\nType=Application\n{text}");
        let languages = variants("de_CH.UTF-8");
        read("x".into(), &text, "/x.desktop".as_ref(), &languages)
    }

    #[test]
    fn reads_what_an_entry_says() {
        let text = "# A comment\nName=Files\nName[de]=Dateien\nName[fr]=Fichiers\n\
            GenericName=File manager\nKeywords=folder;disk;\nIcon=files\n\
            Exec=files --new %U\nTerminal=false\nStartupWMClass=Files\n\
            [Desktop Action new]\nName=New window\nNoDisplay=true\n";
        let entry = entry(text).unwrap();
        assert_eq!(entry.name, "Dateien");
        assert_eq!(entry.what, "File manager");
        assert_eq!(entry.keywords, ["folder", "disk"]);
        assert_eq!(entry.exec, ["files", "--new"]);
        assert!(!entry.terminal);
        for app_id in ["files", "Files", "X"] {
            assert!(entry.calls_itself(app_id), "{app_id}");
        }
        assert!(!entry.calls_itself("") && !entry.calls_itself("file"));
    }

    #[test]
    fn leaves_out_what_is_not_for_menus() {
        let with = |line: &str| entry(&format!("Name=A\nExec=a\n{line}"));
        assert!(with("").is_some());
        for line in [
            "NoDisplay=true",
            "Hidden=true",
            "OnlyShowIn=GNOME;",
            "TryExec=/no/such/program",
        ] {
            assert!(with(line).is_none(), "{line}");
        }
        assert!(entry("Name=A").is_none(), "nothing to run");
        assert!(read("x".into(), "Name=A\nExec=a", "/x".as_ref(), &[]).is_none());
    }

    #[test]
    fn splits_a_command_as_the_standard_says() {
        let split = |line: &str| command(&unescape(line), "My App", Some("pic"), "/a b".as_ref());
        let is = |line: &str, words: &[&str]| assert_eq!(split(line).unwrap(), words, "{line}");
        is("a  b\tc", &["a", "b", "c"]);
        is(
            r#""/opt/My App/run" --x="1 2""#,
            &["/opt/My App/run", "--x=1 2"],
        );
        is(
            r#"sh -c "echo \\"\\$HOME\\"" "#,
            &["sh", "-c", r#"echo "$HOME""#],
        );
        is("a %f %U b", &["a", "b"]);
        is(
            "a --title %c 100%% %k",
            &["a", "--title", "My App", "100%", "/a b"],
        );
        is("a %i", &["a", "--icon", "pic"]);
        is(r#"a "" b"#, &["a", "", "b"]);
        for line in ["", "%f", r#"a "b"#, "a %"] {
            assert!(split(line).is_none(), "{line}");
        }
    }

    #[test]
    fn knows_your_languages() {
        assert_eq!(
            variants("de_CH.UTF-8@x"),
            ["de_CH@x", "de_CH", "de@x", "de"]
        );
        assert_eq!(variants("C"), ["C"]);
    }

    #[test]
    fn the_first_directory_wins_and_names_are_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = ["own", "shared"].map(|dir| tmp.path().join(dir));
        let write = |dir: &Path, file: &str, text: &str| {
            let path = dir.join("applications").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = format!("[Desktop Entry]\nType=Application\nExec=x\n{text}\n");
            fs::write(path, text).unwrap();
        };
        write(&dirs[0], "b.desktop", "Name=beta mine");
        write(&dirs[0], "gone.desktop", "Name=Gone\nHidden=true");
        write(&dirs[1], "b.desktop", "Name=Beta");
        write(&dirs[1], "gone.desktop", "Name=Gone");
        write(&dirs[1], "kde/a.desktop", "Name=Alpha");
        write(&dirs[1], "z.desktop", "Name=Zeta");
        write(&dirs[1], "readme.txt", "Name=No");
        // As on NixOS, some are symlinks.
        let link = dirs[0].join("applications/c.desktop");
        std::os::unix::fs::symlink(dirs[1].join("applications/z.desktop"), link).unwrap();
        let found = installed(&dirs, &[]);
        let names: Vec<_> = found.iter().map(|e| (&e.name[..], &e.id[..])).collect();
        assert_eq!(
            names,
            [
                ("Alpha", "kde-a"),
                ("beta mine", "b"),
                ("Zeta", "c"),
                ("Zeta", "z"),
            ]
        );
    }

    #[test]
    fn finds_the_sharpest_icon() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = [tmp.path().join("a"), tmp.path().join("b")];
        let put = |path: &str| {
            let path = tmp.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
            path
        };
        put("a/icons/hicolor/48x48/apps/x.png");
        let sharp = put("b/icons/hicolor/scalable/apps/x.svg");
        let old = put("b/pixmaps/old.png");
        assert_eq!(icon("x", &dirs), Some(sharp.clone()));
        assert_eq!(icon("x.png", &dirs), Some(sharp.clone()));
        assert_eq!(icon(sharp.to_str().unwrap(), &dirs), Some(sharp));
        assert_eq!(icon("old", &dirs), Some(old));
        assert_eq!(icon("none", &dirs), None);
    }
}
