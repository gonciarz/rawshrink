//! The command line: which command runs, and on which files.

mod args;
mod commands;
mod files;
mod wildcard;

use std::path::Path;

use rawshrink::Result;

use args::{USAGE, USAGE_VERIFY, encoder_options, no_options};

/// `false`: no error, but different, changed or not proven
pub fn run(args: &[String]) -> Result<bool> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            Ok(true)
        }
        ["--help" | "-h" | "help", "verify"] => {
            println!("{USAGE_VERIFY}");
            Ok(true)
        }
        ["checksum", "--dump", f] => commands::dump(f).map(|()| true),
        ["lossless", ref rest @ ..] => {
            let (settings, rest) = encoder_options(rest, false)?;
            convert(&rest, |i, o| {
                commands::lossless_file(i, o, settings.encoder)
            })
        }
        ["lossy", ref rest @ ..] => {
            let (settings, rest) = encoder_options(rest, true)?;
            convert(&rest, |i, o| commands::lossy_file(i, o, settings))
        }
        ["restore", ref rest @ ..] => convert(rest, commands::restore_file),
        ["checksum", ref files @ ..] if files.iter().any(|f| *f != "--prove") => {
            let prove = files.contains(&"--prove");
            let files: Vec<&str> = files.iter().copied().filter(|f| *f != "--prove").collect();
            no_options(&files)?;
            let files = wildcard::expand(&files)?;
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            let mut good = true;
            each(&files, |f| {
                good &= commands::checksum(f, prove)?;
                Ok(())
            })?;
            Ok(good)
        }
        ["compare", a, b] => commands::compare(a, b),
        ["compare" | "checksum", ..] => Err(USAGE_VERIFY.into()),
        _ => Err(USAGE.into()),
    }
}

/// Run `job` for every file and go on after errors, which are reported and give an error at the end
fn each(files: &[&str], mut job: impl FnMut(&str) -> Result<()>) -> Result<()> {
    let mut failed = 0;
    for f in files {
        if let Err(e) = job(f) {
            eprintln!("{}", named(f, e));
            failed += 1;
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} of {} files failed", files.len()).into()),
    }
}

/// The error with the name of the file in front, if it isn't there yet
fn named(file: &str, e: rawshrink::Error) -> rawshrink::Error {
    let e = e.to_string();
    if e.starts_with(file) {
        e.into()
    } else {
        format!("{file}: {e}").into()
    }
}

/// The commands that make a file out of another one
fn convert(args: &[&str], job: impl Fn(&Path, &Path) -> Result<()>) -> Result<bool> {
    no_options(args)?;
    let [input, output] = *args else {
        return Err("one INPUT and one OUTPUT are needed, see rawshrink --help".into());
    };
    job(Path::new(input), Path::new(output)).map_err(|e| {
        // Errors about the output name it already
        if e.to_string().starts_with(output) {
            e
        } else {
            named(input, e)
        }
    })?;
    Ok(true)
}
