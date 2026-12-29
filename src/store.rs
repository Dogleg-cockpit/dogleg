//! Plain JSON records in `.local`. A write lands whole or not at all, and a
//! file that cannot be read is set aside instead of being written over.
use std::{fs, io, path::Path};

/// Write beside the file and swap it in, so a stop halfway leaves the old one.
pub fn put(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let path = path.as_ref();
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut file = fs::File::create(&tmp)?;
    io::Write::write_all(&mut file, bytes.as_ref())?;
    // On the disk before it takes the old one's place.
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}
/// The bytes of a record, or None when there is none yet. A file that is
/// there but cannot be opened, because another program holds it, is tried
/// again for a few seconds. After that Dogleg stops: started as if it were
/// new, the first save would write an empty record over it.
pub fn read(path: impl AsRef<Path>) -> Option<Vec<u8>> {
    let path = path.as_ref();
    let mut tries = 0;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) if tries >= 15 => panic!(
                "{} is there but cannot be read ({e}). Dogleg did not start, so that nothing is written over it.",
                path.display()
            ),
            Err(_) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
}
/// Read a record. A missing one is new. A damaged one is kept under another
/// name, because the next save would replace it with an empty one.
pub fn get<T: serde::de::DeserializeOwned + Default>(path: impl AsRef<Path>) -> T {
    let path = path.as_ref();
    let Some(bytes) = read(path) else {
        return T::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|why| {
        let mut aside = path.as_os_str().to_owned();
        aside.push(format!(".unreadable-{}", crate::earnings::now()));
        tracing::warn!("{} could not be read and was set aside: {why}", path.display());
        let _ = fs::rename(path, aside);
        T::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_damaged_record_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("dogleg-store-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("list.json");
        assert_eq!(get::<Vec<u8>>(&path), [] as [u8; 0]);
        put(&path, "[1,2]").unwrap();
        assert_eq!(get::<Vec<u8>>(&path), [1, 2]);
        assert!(!dir.join("list.json.tmp").exists());
        // Half a file, as a stop in the middle of a plain write leaves it.
        fs::write(&path, "[1,").unwrap();
        assert_eq!(get::<Vec<u8>>(&path), [] as [u8; 0]);
        assert!(!path.exists());
        let kept: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read(kept[0].path()).unwrap(), b"[1,");
        fs::remove_dir_all(dir).unwrap();
    }
}
