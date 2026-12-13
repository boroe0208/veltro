//! Launch Linux desktop entries and executables without invoking a shell on user input.
use super::applications::parse_desktop_entry;
use crate::search::{Application, Target};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Open,
    Reveal,
    Elevate,
}

fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = exec.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if !in_single => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }

    // Strip freedesktop.org Exec field codes (%f, %F, %u, %U, %i, %c, %k, etc.).
    let mut cleaned = Vec::with_capacity(args.len());
    for arg in args {
        if arg.len() == 2 && arg.starts_with('%') {
            if arg == "%%" {
                cleaned.push("%".into());
            }
            continue;
        }
        cleaned.push(arg.replace("%%", "%"));
    }
    cleaned
}

fn spawn_detached(mut cmd: Command, name: &str) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open {name}. {e}"))
}

pub fn launch(app: &Application, action: Action) -> Result<(), String> {
    let Target::File(path) = &app.target else {
        return Err(format!("Unsupported target for {}.", app.name));
    };

    if action == Action::Reveal {
        let dir = path.parent().unwrap_or_else(|| Path::new("/"));
        let mut cmd = Command::new("xdg-open");
        cmd.arg(dir);
        return spawn_detached(cmd, &app.name);
    }

    let (program, args, workdir) = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("desktop"))
    {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Could not read {}. {e}", path.display()))?;
        let entry = parse_desktop_entry(&text)
            .ok_or_else(|| format!("Invalid desktop entry for {}.", app.name))?;
        let mut parts = split_exec(entry.exec);
        if parts.is_empty() {
            return Err(format!("Missing command for {}.", app.name));
        }
        let program = parts.remove(0);
        if entry.terminal {
            let mut term_args = vec!["-e".to_string(), program];
            term_args.extend(parts);
            (
                "x-terminal-emulator".to_string(),
                term_args,
                entry.path.map(String::from),
            )
        } else {
            (program, parts, entry.path.map(String::from))
        }
    } else {
        (path.to_string_lossy().into_owned(), Vec::new(), None)
    };

    let mut cmd = if action == Action::Elevate {
        let mut c = Command::new("pkexec");
        c.arg(&program).args(&args);
        c
    } else {
        let mut c = Command::new(&program);
        c.args(&args);
        c
    };

    if let Some(dir) = workdir {
        cmd.current_dir(dir);
    }
    spawn_detached(cmd, &app.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_exec_and_strips_field_codes() {
        assert_eq!(
            split_exec(r#""/opt/My App/app" --flag="hello world" %U %f"#),
            vec!["/opt/My App/app", "--flag=hello world"]
        );
        assert_eq!(
            split_exec("env FOO=1 /usr/bin/firefox %u"),
            vec!["env", "FOO=1", "/usr/bin/firefox"]
        );
    }
}
