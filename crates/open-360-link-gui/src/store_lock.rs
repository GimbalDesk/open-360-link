use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

pub(crate) struct StoreLock(File);

impl StoreLock {
    pub(crate) fn acquire(store: &Path) -> io::Result<Self> {
        // JSON is replaced atomically. Keep the lock on a separate, stable file.
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(store.with_extension("lock"))?;
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        // A concurrently spawned child can briefly inherit the open file description.
        // Release ownership here even if its descriptor stays open until exec.
        let _ = self.0.unlock();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn finishing_an_edit_releases_its_lock_even_while_a_child_holds_a_duplicate_fd() {
        let directory = tempfile::tempdir().unwrap();
        let store = directory.path().join("profiles.json");
        let parent = StoreLock::acquire(&store).unwrap();
        // dup and fork both preserve the same underlying open-file description.
        let inherited = parent.0.try_clone().unwrap();
        assert_eq!(
            StoreLock::acquire(&store).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(parent);
        let next = StoreLock::acquire(&store).expect("next edit must not wait for child exec/exit");
        drop(inherited);
        drop(next);
    }
}
