//! Binary policy only. Include from main.rs, not from openplayd::auth.
use std::ffi::OsString;

/// Only the first argument *after* --native, --music, --mirror or --direct may opt in.
pub fn persistent(args: &mut Vec<OsString>) -> Result<bool, ()> {
    if args.iter().skip(1).any(|a| a == "--persistent") {
        return Err(());
    }
    if args.first().is_some_and(|a| a == "--persistent") {
        args.remove(0);
        return Ok(true);
    }
    Ok(false)
}

#[cfg(feature = "pairing")]
use openplayd::auth::trust::{Store, System};

#[cfg(feature = "pairing")]
fn directory() -> Result<std::path::PathBuf, ()> {
    use std::{env, path::PathBuf};
    let home = || {
        env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(())
    };
    #[cfg(target_os = "macos")]
    let state = home()?.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let state = match env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => home()?.join(".local/state"),
    };
    Ok(state.join("openplayd"))
}

#[cfg(all(feature = "pairing", feature = "discovery"))]
pub fn enable(receiver: openplayd::native::Receiver) -> Result<openplayd::native::Receiver, ()> {
    let store = Store::open(&directory()?, &System).map_err(|_| ())?;
    Ok(receiver.with_trust(store))
}

/// Top-level management never starts a listener or provisions a missing store.
pub fn manage(args: &[OsString]) -> Option<Result<(), ()>> {
    let command = args.first()?.to_str()?;
    if !matches!(
        command,
        "--list-pairings" | "--forget-pairing" | "--forget-all-pairings"
    ) {
        return None;
    }
    #[cfg(not(feature = "pairing"))]
    return Some(Err(()));
    #[cfg(feature = "pairing")]
    Some((|| {
        let handle = match (command, &args[1..]) {
            ("--list-pairings" | "--forget-all-pairings", []) => None,
            ("--forget-pairing", [arg]) => Some(
                arg.to_str()
                    .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or(())?,
            ),
            _ => return Err(()),
        };
        let store = Store::existing(&directory()?, &System).map_err(|_| ())?;
        run(&store, command, handle, std::io::stdout().lock())
    })())
}

#[cfg(feature = "pairing")]
pub(crate) fn run(
    store: &Store,
    command: &str,
    handle: Option<&str>,
    mut output: impl std::io::Write,
) -> Result<(), ()> {
    match (command, handle) {
        ("--list-pairings", None) => {
            for handle in store.list().map_err(|_| ())? {
                writeln!(output, "{handle}").map_err(|_| ())?;
            }
            Ok(())
        }
        ("--forget-pairing", Some(h)) => store.forget(h).map_err(|_| ()),
        ("--forget-all-pairings", None) => store.forget_all().map_err(|_| ()),
        _ => Err(()),
    }
}

#[test]
fn explicit_only_before_other_options_and_exact_management_arity() {
    let mut args = vec!["--persistent".into(), "--bind".into()];
    assert_eq!(persistent(&mut args), Ok(true));
    assert_eq!(persistent(&mut args), Ok(false));
    for prior in ["--persistent", "--sound"] {
        assert!(persistent(&mut vec![prior.into(), "--persistent".into()]).is_err());
    }
    assert_eq!(manage(&args), None);
    for cmd in [
        "--list-pairings",
        "--forget-pairing",
        "--forget-all-pairings",
    ] {
        assert_eq!(manage(&[cmd.into(), "bad".into()]), Some(Err(())));
    }
    #[cfg(all(feature = "pairing", feature = "discovery"))]
    let _ = enable;
}
