//! Where saves and the player's identity are kept on this computer.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// A name that is safe to use as a file name.
pub fn parse_name(text: &str) -> Result<String, String> {
    let fine = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    if !text.is_empty() && text.len() <= 40 && text.chars().all(fine) {
        Ok(text.into())
    } else {
        Err("use up to 40 letters, digits, - and _".into())
    }
}

/// The file that a world is saved in.
pub fn world_path(name: &str) -> io::Result<PathBuf> {
    Ok(folder()?.join("saves").join(format!("{name}.ron")))
}

/// The number that servers know a player on this computer by. It is made up the
/// first time and kept, so that the player gets their body back.
pub fn account(player: &str) -> io::Result<u64> {
    account_in(&folder()?.join("players"), player)
}

fn account_in(folder: &Path, player: &str) -> io::Result<u64> {
    let path = folder.join(format!("{player}.txt"));
    match fs::read_to_string(&path) {
        Ok(text) => text.trim().parse().map_err(|_| {
            Error::new(
                ErrorKind::InvalidData,
                format!("{} is damaged", path.display()),
            )
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let account: u64 = rand::random();
            fs::create_dir_all(folder)?;
            fs::write(&path, account.to_string())?;
            Ok(account)
        }
        Err(error) => Err(error),
    }
}

fn folder() -> io::Result<PathBuf> {
    dirs::data_dir()
        .map(|folder| folder.join("untitled-spessman-game"))
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "this computer has no place for saves"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_player_keeps_their_own_account() {
        let folder = std::env::temp_dir().join(format!("spessman-players-{}", std::process::id()));
        let first = account_in(&folder, "ann").unwrap();
        assert_eq!(account_in(&folder, "ann").unwrap(), first);
        assert_ne!(account_in(&folder, "bob").unwrap(), first);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        assert!(parse_name("my-ship_2").is_ok());
        for bad in ["", "../x", "a/b", "a\\b", "a.b"] {
            assert!(parse_name(bad).is_err(), "{bad}");
        }
    }
}
