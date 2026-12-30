//! `*` and `?` in file names on Windows, whose shell leaves them to the program. Other shells have already replaced them.

use std::path::Path;

use rawshrink::Result;

/// Replace every pattern by the files it matches, sorted by name. A pattern without a match is an error.
pub fn expand(args: &[&str]) -> Result<Vec<String>> {
    if cfg!(windows) {
        expand_all(args)
    } else {
        Ok(args.iter().map(|a| a.to_string()).collect())
    }
}

fn expand_all(args: &[&str]) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for arg in args {
        let path = Path::new(arg);
        let pattern = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !pattern.contains(['*', '?']) {
            files.push(arg.to_string());
            continue;
        }
        let folder = path.parent().unwrap_or(Path::new(""));
        let read = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        let mut found = Vec::new();
        for entry in std::fs::read_dir(read).map_err(|e| format!("{arg}: {e}"))? {
            let entry = entry.map_err(|e| format!("{arg}: {e}"))?;
            if !matches(pattern, &entry.file_name().to_string_lossy()) || entry.path().is_dir() {
                continue;
            }
            let file = folder.join(entry.file_name());
            let file = file
                .to_str()
                .ok_or_else(|| format!("{}: the name is not valid Unicode", file.display()))?;
            found.push(file.to_string());
        }
        if found.is_empty() {
            return Err(format!("{arg}: no such file").into());
        }
        found.sort();
        files.append(&mut found);
    }
    Ok(files)
}

/// `*` is any text, `?` is one character; small and capital letters are the same, as in Windows file names
fn matches(pattern: &str, name: &str) -> bool {
    let chars = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<_>>();
    let (pattern, name) = (chars(pattern), chars(name));
    let (mut p, mut n) = (0, 0);
    // The last `*`, and where the text behind it was tried
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, n));
            p += 1;
        } else if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((at, tried)) = star {
            star = Some((at, tried + 1));
            p = at + 1;
            n = tried + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (pattern, name) in [
            ("*.NEF", "a.nef"),
            ("*.nef", "A.B.NEF"),
            ("DSC_????.NEF", "DSC_0001.NEF"),
            ("*", "a"),
            ("a*b*c", "aXbXbc"),
            ("a**", "a"),
        ] {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("*.NEF", "a.nef.part"),
            ("*.NEF", "nef"),
            ("DSC_????.NEF", "DSC_001.NEF"),
            ("a*b", "ac"),
            ("?", ""),
        ] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn files_are_found_sorted_and_missing_ones_are_errors() {
        let folder =
            std::env::temp_dir().join(format!("rawshrink-wildcard-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        for name in ["b.nef", "a.NEF", "c.dng"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        std::fs::create_dir(folder.join("d.nef")).unwrap();
        let path = |name: &str| folder.join(name).to_str().unwrap().to_string();
        let found = expand_all(&[&path("*.nef"), "plain"]);
        let none = expand_all(&[&path("*.cr2")]);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            found.unwrap(),
            [path("a.NEF"), path("b.nef"), "plain".into()]
        );
        assert!(none.is_err());
    }
}
