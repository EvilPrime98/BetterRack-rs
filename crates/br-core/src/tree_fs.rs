//! A `LibraryFs` over a document-tree provider (Android's Storage Access Framework).
//!
//! A tree is addressed by an opaque document id, not by path. `TreeFs` hands out path-like ids so
//! the rest of the core (joins, `resolve_in`, uids) keeps working: `/saf/<key>/<label>/Series/a.cbz`
//! where `<key>` names a registered tree and `<label>` is its display name. Every other path
//! falls through to `StdFs` (app-private folders).

use crate::fs::{DirEntry, FileMeta, LibraryFs, ReadSeek, StdFs};
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, RwLock};

pub const PREFIX: &str = "/saf";

#[derive(Debug, Clone)]
pub struct Document {
    pub id: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime_ms: f64,
}

pub trait DocumentProvider: Send + Sync {
    /// Children of the directory document `doc_id` inside the tree `tree`.
    fn children(&self, tree: &str, doc_id: &str) -> io::Result<Vec<Document>>;
    fn open(&self, tree: &str, doc_id: &str) -> io::Result<Box<dyn ReadSeek>>;

    fn check_writable(&self, _tree: &str) -> io::Result<()> {
        Err(io::ErrorKind::ReadOnlyFilesystem.into())
    }
    fn create_dir(&self, _tree: &str, _parent_id: &str, _name: &str) -> io::Result<String> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn create_file(
        &self,
        _tree: &str,
        _parent_id: &str,
        _name: &str,
    ) -> io::Result<(String, Box<dyn Write>)> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn rename(&self, _tree: &str, _doc_id: &str, _name: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn delete(&self, _tree: &str, _doc_id: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn move_document(
        &self,
        _tree: &str,
        _doc_id: &str,
        _from_parent_id: &str,
        _to_parent_id: &str,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub struct TreeFs<P> {
    provider: P,
    /// Tree key -> root document id.
    roots: RwLock<HashMap<String, String>>,
    /// Documents seen by `list_dir`, by virtual path. Lets `stat` and `open` skip a listing.
    seen: Mutex<HashMap<String, Document>>,
}

/// `/saf/<key>/<label>[/rest...]` -> (key, number of segments after the label).
fn split(path: &str) -> Option<(&str, usize)> {
    let rest = path.strip_prefix(PREFIX)?.strip_prefix('/')?;
    let mut it = rest.split('/').filter(|s| !s.is_empty());
    let key = it.next()?;
    it.next()?;
    Some((key, it.count()))
}

/// The virtual path of a tree's root.
pub fn root_path(key: &str, label: &str) -> String {
    format!("{PREFIX}/{key}/{label}")
}

fn not_found(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("not found: {path}"))
}

impl<P: DocumentProvider> TreeFs<P> {
    pub fn new(provider: P) -> Self {
        Self {
            provider,
            roots: RwLock::default(),
            seen: Mutex::default(),
        }
    }

    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// Makes `/saf/<key>/...` resolvable. Returns the root's virtual path.
    pub fn register(&self, key: &str, label: &str, root_doc_id: &str) -> String {
        self.roots
            .write()
            .unwrap()
            .insert(key.to_string(), root_doc_id.to_string());
        root_path(key, label)
    }

    pub fn unregister(&self, key: &str) {
        self.roots.write().unwrap().remove(key);
        let prefix = format!("{PREFIX}/{key}/");
        self.seen
            .lock()
            .unwrap()
            .retain(|p, _| !p.starts_with(&prefix));
    }

    fn root_doc(&self, key: &str) -> io::Result<String> {
        self.roots
            .read()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("unknown tree {key}")))
    }

    /// The document at `path`, or `None` for a tree root.
    fn document(&self, path: &str) -> io::Result<(String, Option<Document>)> {
        let clean = path.trim_end_matches('/');
        let (key, below) = split(clean).ok_or_else(|| not_found(path))?;
        let key = key.to_string();
        self.root_doc(&key)?;
        if below == 0 {
            return Ok((key, None));
        }
        if let Some(d) = self.seen.lock().unwrap().get(clean) {
            return Ok((key, Some(d.clone())));
        }
        let parent = clean.rsplit_once('/').map_or("", |(p, _)| p);
        self.list(parent)?;
        let doc = self.seen.lock().unwrap().get(clean).cloned();
        doc.map(|d| (key, Some(d))).ok_or_else(|| not_found(path))
    }

    fn ensure_dir(&self, dir: &str) -> io::Result<(String, String)> {
        let clean = dir.trim_end_matches('/');
        let (key, below) = split(clean).ok_or_else(|| not_found(dir))?;
        let mut id = self.root_doc(key)?;
        let segments: Vec<&str> = clean.split('/').filter(|s| !s.is_empty()).collect();
        for name in &segments[segments.len() - below..] {
            if matches!(*name, "." | "..") {
                return Err(not_found(dir));
            }
            id = self.child_dir(key, &id, name)?;
        }
        Ok((key.to_string(), id))
    }

    fn child_dir(&self, key: &str, parent_id: &str, name: &str) -> io::Result<String> {
        let kids = self.provider.children(key, parent_id)?;
        match kids.into_iter().find(|d| d.name == name) {
            Some(d) if d.is_dir => Ok(d.id),
            Some(_) => Err(io::Error::other(format!("not a directory: {name}"))),
            None => self.provider.create_dir(key, parent_id, name),
        }
    }

    fn forget(&self) {
        self.seen.lock().unwrap().clear();
    }

    fn writable_document(&self, path: &str) -> io::Result<(String, Document)> {
        LibraryFs::check_writable(self, path)?;
        match self.document(path)? {
            (key, Some(doc)) => Ok((key, doc)),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    fn dir_id(&self, path: &str) -> io::Result<(String, String)> {
        match self.document(path)? {
            (key, None) => {
                let id = self.root_doc(&key)?;
                Ok((key, id))
            }
            (key, Some(d)) if d.is_dir => Ok((key, d.id)),
            _ => Err(io::Error::other(format!("not a directory: {path}"))),
        }
    }

    fn move_in_place(&self, from: &str, to: &str) -> io::Result<bool> {
        let (Some((from_key, _)), Some((to_key, _))) = (split(from), split(to)) else {
            return Ok(false);
        };
        let (Some((from_dir, from_name)), Some((to_dir, to_name))) =
            (from.rsplit_once('/'), to.rsplit_once('/'))
        else {
            return Ok(false);
        };
        if from_key != to_key {
            return Ok(false);
        }
        let (key, doc) = self.writable_document(from)?;
        if from_dir == to_dir {
            self.provider.rename(&key, &doc.id, to_name)?;
        } else if from_name == to_name {
            let ((_, old), (_, new)) = (self.dir_id(from_dir)?, self.dir_id(to_dir)?);
            self.provider.move_document(&key, &doc.id, &old, &new)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn copy_tree(&self, from: &str, to: &str) -> io::Result<()> {
        if self.stat(from)?.is_dir {
            self.create_dir_all(to)?;
            for entry in self.list_dir(from)? {
                self.copy_tree(&entry.path, &format!("{to}/{}", entry.name))?;
            }
            return Ok(());
        }
        let mut source = self.open(from)?;
        if !to.starts_with(PREFIX) {
            let mut out = std::fs::File::create_new(to)?;
            io::copy(&mut source, &mut out)?;
            return Ok(());
        }
        let (dir, name) = to.rsplit_once('/').ok_or_else(|| not_found(to))?;
        let (key, parent) = self.ensure_dir(dir)?;
        let (id, mut out) = self
            .provider
            .create_file(&key, &parent, &format!("{name}.part"))?;
        let copied = io::copy(&mut source, &mut out).and_then(|_| out.flush());
        drop(out);
        if let Err(e) = copied.and_then(|()| self.provider.rename(&key, &id, name)) {
            let _ = self.provider.delete(&key, &id);
            return Err(e);
        }
        Ok(())
    }

    fn copy_into(&self, key: &str, parent_id: &str, from: &Path) -> io::Result<()> {
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type()?.is_dir() {
                let id = self.child_dir(key, parent_id, &name)?;
                self.copy_into(key, &id, &entry.path())?;
                continue;
            }
            let part = format!("{name}.part");
            let existing = self.provider.children(key, parent_id)?;
            if let Some(stale) = existing.iter().find(|d| d.name == part) {
                self.provider.delete(key, &stale.id)?;
            }
            let (id, mut out) = self.provider.create_file(key, parent_id, &part)?;
            let copied = std::fs::File::open(entry.path())
                .and_then(|mut file| io::copy(&mut file, &mut out))
                .and_then(|_| out.flush());
            drop(out);
            if let Err(e) = copied {
                let _ = self.provider.delete(key, &id);
                return Err(e);
            }
            if let Some(old) = existing.iter().find(|d| d.name == name && !d.is_dir) {
                self.provider.delete(key, &old.id)?;
            }
            self.provider.rename(key, &id, &name)?;
        }
        Ok(())
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        let dir = dir.trim_end_matches('/');
        let (key, doc_id) = self.dir_id(dir)?;
        let kids = self.provider.children(&key, &doc_id)?;
        let mut seen = self.seen.lock().unwrap();
        let prefix = format!("{dir}/");
        // Drop stale direct children; deeper entries stay valid until their own listing.
        seen.retain(|p, _| !p.starts_with(&prefix) || p[prefix.len()..].contains('/'));
        Ok(kids
            .into_iter()
            .map(|d| {
                let path = format!("{prefix}{}", d.name);
                let entry = DirEntry {
                    name: d.name.clone(),
                    path: path.clone(),
                    is_dir: d.is_dir,
                };
                seen.insert(path, d);
                entry
            })
            .collect())
    }

    fn remove_dir_or_file(&self, path: &str) -> io::Result<()> {
        if self.stat(path)?.is_dir {
            self.remove_dir_all(path)
        } else {
            self.remove_file(path)
        }
    }
}

impl<P: DocumentProvider> LibraryFs for TreeFs<P> {
    fn is_virtual(&self, dir: &str) -> bool {
        split(dir).is_some()
    }

    fn check_writable(&self, dir: &str) -> io::Result<()> {
        let Some((key, _)) = split(dir) else {
            return Ok(());
        };
        self.root_doc(key)?;
        self.provider.check_writable(key)
    }

    fn create_dir_all(&self, dir: &str) -> io::Result<()> {
        if !dir.starts_with(PREFIX) {
            return StdFs.create_dir_all(dir);
        }
        LibraryFs::check_writable(self, dir)?;
        let made = self.ensure_dir(dir);
        self.forget();
        made.map(|_| ())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        if !from.starts_with(PREFIX) && !to.starts_with(PREFIX) {
            return StdFs.rename(from, to);
        }
        LibraryFs::check_writable(self, from)?;
        LibraryFs::check_writable(self, to)?;
        if self.exists(to) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let moved = self.move_in_place(from, to);
        self.forget();
        if matches!(moved, Ok(true)) {
            return Ok(());
        }
        if let Err(e) = self.copy_tree(from, to) {
            self.forget();
            if self.exists(from) && self.exists(to) {
                let _ = self.remove_dir_or_file(to);
            }
            return Err(e);
        }
        self.forget();
        self.remove_dir_or_file(from)
    }

    fn remove_file(&self, path: &str) -> io::Result<()> {
        if !path.starts_with(PREFIX) {
            return StdFs.remove_file(path);
        }
        let (key, doc) = self.writable_document(path)?;
        if doc.is_dir {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        let result = self.provider.delete(&key, &doc.id);
        self.forget();
        result
    }

    fn remove_dir_all(&self, dir: &str) -> io::Result<()> {
        if !dir.starts_with(PREFIX) {
            return StdFs.remove_dir_all(dir);
        }
        let (key, doc) = self.writable_document(dir)?;
        if !doc.is_dir {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let result = self.provider.delete(&key, &doc.id);
        self.forget();
        result
    }

    fn remove_empty_dir(&self, dir: &str) -> io::Result<()> {
        if !dir.starts_with(PREFIX) {
            return StdFs.remove_empty_dir(dir);
        }
        if !self.list(dir)?.is_empty() {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        self.remove_dir_all(dir)
    }

    fn publish(&self, staged: &Path, dir: &str) -> io::Result<()> {
        let (key, id) = self.ensure_dir(dir)?;
        let result = self.copy_into(&key, &id, staged);
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        self.seen
            .lock()
            .unwrap()
            .retain(|p, _| !p.starts_with(&prefix));
        result
    }

    fn list_dir(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        if dir.starts_with(PREFIX) {
            self.list(dir)
        } else {
            StdFs.list_dir(dir)
        }
    }

    fn stat(&self, path: &str) -> io::Result<FileMeta> {
        if !path.starts_with(PREFIX) {
            return StdFs.stat(path);
        }
        Ok(match self.document(path)?.1 {
            None => FileMeta {
                is_dir: true,
                size: 0,
                mtime_ms: 0.0,
            },
            Some(d) => FileMeta {
                is_dir: d.is_dir,
                size: d.size,
                mtime_ms: d.mtime_ms,
            },
        })
    }

    fn open(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        if !path.starts_with(PREFIX) {
            return StdFs.open(path);
        }
        match self.document(path)? {
            (key, Some(d)) if !d.is_dir => self.provider.open(&key, &d.id),
            _ => Err(io::Error::other(format!("not a file: {path}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Fake;
    fn doc(id: &str, name: &str, is_dir: bool, size: u64) -> Document {
        Document {
            id: id.into(),
            name: name.into(),
            is_dir,
            size,
            mtime_ms: 5.0,
        }
    }
    impl DocumentProvider for Fake {
        fn children(&self, tree: &str, id: &str) -> io::Result<Vec<Document>> {
            assert_eq!(tree, "k1");
            Ok(match id {
                "root" => vec![
                    doc("d1", "Series", true, 0),
                    doc("f0", "loose.cbz", false, 9),
                ],
                "d1" => vec![doc("f1", "a.cbz", false, 3)],
                _ => return Err(not_found(id)),
            })
        }
        fn open(&self, _: &str, id: &str) -> io::Result<Box<dyn ReadSeek>> {
            Ok(Box::new(Cursor::new(format!("body-{id}").into_bytes())))
        }
    }

    fn fs() -> (TreeFs<Fake>, String) {
        let fs = TreeFs::new(Fake);
        let root = fs.register("k1", "Comics", "root");
        (fs, root)
    }

    #[test]
    fn lists_stats_and_opens_through_virtual_paths() {
        let (fs, root) = fs();
        assert_eq!(root, "/saf/k1/Comics");
        let mut top = fs.list_dir(&root).unwrap();
        top.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(top[1].path, "/saf/k1/Comics/loose.cbz");
        assert!(top[0].is_dir);
        let sub = fs.list_dir(&top[0].path).unwrap();
        assert_eq!(sub[0].path, "/saf/k1/Comics/Series/a.cbz");
        assert_eq!(fs.stat(&sub[0].path).unwrap().size, 3);
        assert_eq!(fs.read(&sub[0].path).unwrap(), b"body-f1");
        assert!(fs.stat(&root).unwrap().is_dir);
    }

    #[test]
    fn stat_and_open_resolve_without_a_prior_listing() {
        let (fs, _) = fs();
        assert_eq!(fs.read("/saf/k1/Comics/Series/a.cbz").unwrap(), b"body-f1");
        assert!(fs.stat("/saf/k1/Comics/Series").unwrap().is_dir);
        assert_eq!(
            fs.stat("/saf/k1/Comics/Series/nope.cbz")
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        assert!(fs.stat("/saf/other/Comics").is_err());
    }

    struct Disk;
    impl DocumentProvider for Disk {
        fn children(&self, _: &str, id: &str) -> io::Result<Vec<Document>> {
            Ok(std::fs::read_dir(id)?
                .map(|e| {
                    let e = e.unwrap();
                    let path = e.path().to_string_lossy().into_owned();
                    let name = e.file_name().to_string_lossy().into_owned();
                    doc(&path, &name, e.path().is_dir(), 0)
                })
                .collect())
        }
        fn open(&self, _: &str, id: &str) -> io::Result<Box<dyn ReadSeek>> {
            Ok(Box::new(std::fs::File::open(id)?))
        }
        fn create_dir(&self, _: &str, parent: &str, name: &str) -> io::Result<String> {
            let path = Path::new(parent).join(name);
            std::fs::create_dir(&path)?;
            Ok(path.to_string_lossy().into_owned())
        }
        fn create_file(
            &self,
            _: &str,
            parent: &str,
            name: &str,
        ) -> io::Result<(String, Box<dyn Write>)> {
            let path = Path::new(parent).join(name);
            let file = std::fs::File::create_new(&path)?;
            Ok((path.to_string_lossy().into_owned(), Box::new(file)))
        }
        fn rename(&self, _: &str, id: &str, name: &str) -> io::Result<()> {
            std::fs::rename(id, Path::new(id).with_file_name(name))
        }
        fn delete(&self, _: &str, id: &str) -> io::Result<()> {
            if Path::new(id).is_dir() {
                std::fs::remove_dir_all(id)
            } else {
                std::fs::remove_file(id)
            }
        }
        fn check_writable(&self, _: &str) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn device_folders_can_be_changed() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir(tree.path().join("A")).unwrap();
        std::fs::write(tree.path().join("A/x.cbz"), b"x").unwrap();
        let private = tempfile::tempdir().unwrap();
        let outside = private.path().to_string_lossy().into_owned();
        let fs = TreeFs::new(Disk);
        let root = fs.register("k1", "Comics", &tree.path().to_string_lossy());

        fs.create_dir_all(&format!("{root}/B")).unwrap();
        fs.rename(&format!("{root}/A/x.cbz"), &format!("{root}/B/x.cbz"))
            .unwrap();
        assert_eq!(fs.read(&format!("{root}/B/x.cbz")).unwrap(), b"x");
        assert!(!tree.path().join("A/x.cbz").exists());

        fs.rename(&format!("{root}/B"), &format!("{root}/C"))
            .unwrap();
        assert!(tree.path().join("C/x.cbz").exists());
        assert!(fs.remove_empty_dir(&format!("{root}/C")).is_err());

        fs.rename(&format!("{root}/C"), &format!("{outside}/C"))
            .unwrap();
        assert!(private.path().join("C/x.cbz").exists());
        assert!(!tree.path().join("C").exists());
        fs.rename(&format!("{outside}/C/x.cbz"), &format!("{root}/A/y.cbz"))
            .unwrap();
        assert_eq!(std::fs::read(tree.path().join("A/y.cbz")).unwrap(), b"x");

        std::fs::write(tree.path().join("A/z.cbz"), b"z").unwrap();
        let taken = fs.rename(&format!("{root}/A/z.cbz"), &format!("{root}/A/y.cbz"));
        assert_eq!(taken.unwrap_err().kind(), io::ErrorKind::AlreadyExists);

        fs.remove_file(&format!("{root}/A/y.cbz")).unwrap();
        fs.remove_dir_all(&format!("{root}/A")).unwrap();
        assert!(!tree.path().join("A").exists());
        assert!(fs.remove_dir_all(&root).is_err());
        assert!(tree.path().exists());
    }

    #[test]
    fn publish_creates_folders_and_replaces_files() {
        let staged = tempfile::tempdir().unwrap();
        std::fs::create_dir(staged.path().join("Series")).unwrap();
        std::fs::write(staged.path().join("Series/a.cbz"), b"new").unwrap();
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("Sub/Series")).unwrap();
        std::fs::write(tree.path().join("Sub/Series/a.cbz"), b"old").unwrap();
        std::fs::write(tree.path().join("Sub/Series/a.cbz.part"), b"stale").unwrap();

        let fs = TreeFs::new(Disk);
        let root = fs.register("k1", "Comics", &tree.path().to_string_lossy());
        fs.publish(staged.path(), &format!("{root}/Sub")).unwrap();
        fs.publish(staged.path(), &format!("{root}/Missing"))
            .unwrap();

        for dir in ["Sub", "Missing"] {
            let series = tree.path().join(dir).join("Series");
            assert_eq!(std::fs::read(series.join("a.cbz")).unwrap(), b"new");
            assert_eq!(std::fs::read_dir(series).unwrap().count(), 1);
        }
        assert!(fs.publish(staged.path(), &format!("{root}/..")).is_err());
    }

    #[test]
    fn other_paths_use_the_real_filesystem() {
        let (fs, _) = fs();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x"), b"1").unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        assert_eq!(fs.list_dir(&root).unwrap().len(), 1);
        assert!(fs.stat(&root).unwrap().is_dir);
    }
}
