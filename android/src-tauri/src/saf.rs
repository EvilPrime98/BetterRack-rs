use br_core::fs::{LibraryFs, ReadSeek};
use br_core::tree_fs::{Document, DocumentProvider, TreeFs};
use jni::errors::Error as JniError;
use jni::objects::{JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Write};
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

const DIR_MIME: &str = "vnd.android.document/directory";
const COLUMNS: [&str; 5] = ["document_id", "_display_name", "mime_type", "_size", "last_modified"];

fn vm() -> JavaVM {
    // SAFETY: Tauri (tao) initialises `ndk_context` with the process JavaVM before the Rust entry point.
    unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) }.expect("JavaVM")
}

fn context<'a>() -> JObject<'a> {
    // SAFETY: tao keeps a global reference to this object for the process lifetime.
    unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
}

fn io_err(env: &mut JNIEnv, e: JniError) -> io::Error {
    if matches!(e, JniError::JavaException) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    io::Error::other(format!("android: {e}"))
}

fn with_env<R>(f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<R>) -> io::Result<R> {
    let vm = vm();
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| io::Error::other(e.to_string()))?;
    let result = env.with_local_frame(32, |env| f(env));
    result.map_err(|e| io_err(&mut env, e))
}

fn parse_uri<'l>(env: &mut JNIEnv<'l>, s: &str) -> jni::errors::Result<JObject<'l>> {
    let s = env.new_string(s)?;
    env.call_static_method(
        "android/net/Uri",
        "parse",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[(&s).into()],
    )?
    .l()
}

fn resolver<'l>(env: &mut JNIEnv<'l>) -> jni::errors::Result<JObject<'l>> {
    env.call_method(
        &context(),
        "getContentResolver",
        "()Landroid/content/ContentResolver;",
        &[],
    )?
    .l()
}

fn string_of(env: &mut JNIEnv, obj: JObject) -> jni::errors::Result<Option<String>> {
    if obj.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(obj))?.into()))
}

fn document_uri<'l>(env: &mut JNIEnv<'l>, tree: &str, doc_id: &str) -> jni::errors::Result<JObject<'l>> {
    let tree = parse_uri(env, tree)?;
    let id = env.new_string(doc_id)?;
    env.call_static_method(
        "android/provider/DocumentsContract",
        "buildDocumentUriUsingTree",
        "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
        &[(&tree).into(), (&id).into()],
    )?
    .l()
}

fn query<'l>(env: &mut JNIEnv<'l>, uri: &JObject, columns: &[&str]) -> jni::errors::Result<JObject<'l>> {
    let projection = env.new_object_array(columns.len() as i32, "java/lang/String", JObject::null())?;
    for (i, c) in columns.iter().enumerate() {
        let c = env.new_string(c)?;
        env.set_object_array_element(&projection, i as i32, c)?;
    }
    let resolver = resolver(env)?;
    env.call_method(
        &resolver,
        "query",
        "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
        &[uri.into(), (&projection).into(), (&JObject::null()).into(), (&JObject::null()).into(), (&JObject::null()).into()],
    )?
    .l()
}

fn document_from_row(env: &mut JNIEnv, cursor: &JObject) -> jni::errors::Result<Document> {
    let text = |env: &mut JNIEnv, col: i32| -> jni::errors::Result<String> {
        let s = env
            .call_method(cursor, "getString", "(I)Ljava/lang/String;", &[JValue::Int(col)])?
            .l()?;
        Ok(string_of(env, s)?.unwrap_or_default())
    };
    let id = text(env, 0)?;
    let name = text(env, 1)?;
    let mime = text(env, 2)?;
    let mut long =
        |col: i32| -> jni::errors::Result<i64> { env.call_method(cursor, "getLong", "(I)J", &[JValue::Int(col)])?.j() };
    Ok(Document {
        id,
        name,
        is_dir: mime == DIR_MIME,
        size: long(3)?.max(0) as u64,
        mtime_ms: long(4)? as f64,
    })
}

fn read_rows(env: &mut JNIEnv, cursor: JObject) -> jni::errors::Result<Vec<Document>> {
    let mut rows = Vec::new();
    let result = (|| {
        while env.call_method(&cursor, "moveToNext", "()Z", &[])?.z()? {
            let row = env.with_local_frame(16, |env| document_from_row(env, &cursor))?;
            rows.push(row);
        }
        Ok(())
    })();
    let _ = env.call_method(&cursor, "close", "()V", &[]);
    result.map(|()| rows)
}

#[derive(Default)]
pub struct AndroidDocs {
    trees: RwLock<HashMap<String, String>>,
}

impl AndroidDocs {
    fn uri(&self, key: &str) -> io::Result<String> {
        self.trees
            .read()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("unknown tree {key}")))
    }
}

fn descriptor(tree: &str, doc_id: &str, mode: &str) -> io::Result<std::fs::File> {
    let fd = with_env(|env| {
        let uri = document_uri(env, tree, doc_id)?;
        let mode = env.new_string(mode)?;
        let resolver = resolver(env)?;
        let pfd = env
            .call_method(
                &resolver,
                "openFileDescriptor",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
                &[(&uri).into(), (&mode).into()],
            )?
            .l()?;
        if pfd.is_null() {
            return Ok(-1);
        }
        env.call_method(&pfd, "detachFd", "()I", &[])?.i()
    })?;
    if fd < 0 {
        return Err(io::Error::new(io::ErrorKind::NotFound, "provider returned no file"));
    }
    // SAFETY: `detachFd` transferred ownership of the descriptor to us.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

fn create_document(tree: &str, parent_id: &str, mime: &str, name: &str) -> io::Result<String> {
    let id = with_env(|env| {
        let parent = document_uri(env, tree, parent_id)?;
        let mime = env.new_string(mime)?;
        let name = env.new_string(name)?;
        let resolver = resolver(env)?;
        let uri = env
            .call_static_method(
                "android/provider/DocumentsContract",
                "createDocument",
                "(Landroid/content/ContentResolver;Landroid/net/Uri;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;",
                &[(&resolver).into(), (&parent).into(), (&mime).into(), (&name).into()],
            )?
            .l()?;
        if uri.is_null() {
            return Ok(None);
        }
        let id = env
            .call_static_method(
                "android/provider/DocumentsContract",
                "getDocumentId",
                "(Landroid/net/Uri;)Ljava/lang/String;",
                &[(&uri).into()],
            )?
            .l()?;
        string_of(env, id)
    })?;
    id.ok_or_else(|| io::Error::other(format!("provider did not create {name}")))
}

fn has_write_grant(tree: &str) -> io::Result<bool> {
    with_env(|env| {
        let resolver = resolver(env)?;
        let grants = env
            .call_method(&resolver, "getPersistedUriPermissions", "()Ljava/util/List;", &[])?
            .l()?;
        let count = env.call_method(&grants, "size", "()I", &[])?.i()?;
        for i in 0..count {
            let found = env.with_local_frame(8, |env| -> jni::errors::Result<bool> {
                let grant = env
                    .call_method(&grants, "get", "(I)Ljava/lang/Object;", &[JValue::Int(i)])?
                    .l()?;
                let uri = env.call_method(&grant, "getUri", "()Landroid/net/Uri;", &[])?.l()?;
                let text = env.call_method(&uri, "toString", "()Ljava/lang/String;", &[])?.l()?;
                let writes = env.call_method(&grant, "isWritePermission", "()Z", &[])?.z()?;
                Ok(writes && string_of(env, text)?.as_deref() == Some(tree))
            })?;
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

impl DocumentProvider for AndroidDocs {
    fn children(&self, tree: &str, doc_id: &str) -> io::Result<Vec<Document>> {
        let tree = self.uri(tree)?;
        with_env(|env| {
            let tree_uri = parse_uri(env, &tree)?;
            let id = env.new_string(doc_id)?;
            let children = env
                .call_static_method(
                    "android/provider/DocumentsContract",
                    "buildChildDocumentsUriUsingTree",
                    "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
                    &[(&tree_uri).into(), (&id).into()],
                )?
                .l()?;
            let cursor = query(env, &children, &COLUMNS)?;
            if cursor.is_null() {
                return Ok(None);
            }
            read_rows(env, cursor).map(Some)
        })?
        .ok_or_else(|| io::Error::other("the provider did not list the folder"))
    }

    fn open(&self, tree: &str, doc_id: &str) -> io::Result<Box<dyn ReadSeek>> {
        Ok(Box::new(descriptor(&self.uri(tree)?, doc_id, "r")?))
    }

    fn check_writable(&self, tree: &str) -> io::Result<()> {
        if has_write_grant(&self.uri(tree)?)? {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "No write access to this folder. Add it again in Settings.",
        ))
    }

    fn create_dir(&self, tree: &str, parent_id: &str, name: &str) -> io::Result<String> {
        create_document(&self.uri(tree)?, parent_id, DIR_MIME, name)
    }

    fn create_file(&self, tree: &str, parent_id: &str, name: &str) -> io::Result<(String, Box<dyn Write>)> {
        let tree = self.uri(tree)?;
        let id = create_document(&tree, parent_id, "application/octet-stream", name)?;
        let file = descriptor(&tree, &id, "w")?;
        Ok((id, Box::new(file)))
    }

    fn rename(&self, tree: &str, doc_id: &str, name: &str) -> io::Result<()> {
        let tree = self.uri(tree)?;
        with_env(|env| {
            let uri = document_uri(env, &tree, doc_id)?;
            let name = env.new_string(name)?;
            let resolver = resolver(env)?;
            env.call_static_method(
                "android/provider/DocumentsContract",
                "renameDocument",
                "(Landroid/content/ContentResolver;Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
                &[(&resolver).into(), (&uri).into(), (&name).into()],
            )?;
            Ok(())
        })
    }

    fn delete(&self, tree: &str, doc_id: &str) -> io::Result<()> {
        let tree = self.uri(tree)?;
        let deleted = with_env(|env| {
            let uri = document_uri(env, &tree, doc_id)?;
            let resolver = resolver(env)?;
            env.call_static_method(
                "android/provider/DocumentsContract",
                "deleteDocument",
                "(Landroid/content/ContentResolver;Landroid/net/Uri;)Z",
                &[(&resolver).into(), (&uri).into()],
            )?
            .z()
        })?;
        if !deleted {
            return Err(io::Error::other("the provider did not delete the document"));
        }
        Ok(())
    }

    fn move_document(&self, tree: &str, doc_id: &str, from_parent_id: &str, to_parent_id: &str) -> io::Result<()> {
        let tree = self.uri(tree)?;
        let moved = with_env(|env| {
            let uri = document_uri(env, &tree, doc_id)?;
            let from = document_uri(env, &tree, from_parent_id)?;
            let to = document_uri(env, &tree, to_parent_id)?;
            let resolver = resolver(env)?;
            let moved = env
                .call_static_method(
                    "android/provider/DocumentsContract",
                    "moveDocument",
                    "(Landroid/content/ContentResolver;Landroid/net/Uri;Landroid/net/Uri;Landroid/net/Uri;)Landroid/net/Uri;",
                    &[(&resolver).into(), (&uri).into(), (&from).into(), (&to).into()],
                )?
                .l()?;
            Ok(!moved.is_null())
        })?;
        if !moved {
            return Err(io::Error::other("the provider did not move the document"));
        }
        Ok(())
    }
}

fn tree_info(tree: &str) -> io::Result<(String, String)> {
    with_env(|env| {
        let tree_uri = parse_uri(env, tree)?;
        let id = env
            .call_static_method(
                "android/provider/DocumentsContract",
                "getTreeDocumentId",
                "(Landroid/net/Uri;)Ljava/lang/String;",
                &[(&tree_uri).into()],
            )?
            .l()?;
        let root_id = string_of(env, id)?.unwrap_or_default();
        let doc = document_uri(env, tree, &root_id)?;
        let cursor = query(env, &doc, &COLUMNS)?;
        let mut label = String::new();
        if !cursor.is_null() {
            label = read_rows(env, cursor)?
                .into_iter()
                .next()
                .map(|d| d.name)
                .unwrap_or_default();
        }
        Ok((label, root_id))
    })
}

pub struct Saf {
    fs: Arc<TreeFs<AndroidDocs>>,
    store: PathBuf,
}

impl Saf {
    pub fn load(data_dir: &std::path::Path) -> Arc<Self> {
        let store = data_dir.join("saf_trees.json");
        let saved: Vec<Value> = std::fs::read(&store)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let saf = Arc::new(Self {
            fs: Arc::new(TreeFs::new(AndroidDocs::default())),
            store,
        });
        for t in saved {
            let (Some(uri), Some(label)) = (t["uri"].as_str(), t["label"].as_str()) else {
                continue;
            };
            let Some(root_id) = t["rootId"].as_str() else {
                continue;
            };
            saf.register(uri, label, root_id);
        }
        saf
    }

    pub fn fs(&self) -> Arc<dyn LibraryFs> {
        self.fs.clone()
    }

    fn register(&self, uri: &str, label: &str, root_id: &str) -> String {
        let key = tree_key(uri);
        self.fs
            .provider()
            .trees
            .write()
            .unwrap()
            .insert(key.clone(), uri.to_string());
        self.fs.register(&key, label, root_id)
    }

    pub fn add(&self, uri: &str) -> io::Result<String> {
        let (label, root_id) = tree_info(uri)?;
        let label = if label.is_empty() {
            "Library".to_string()
        } else {
            label.replace('/', "-")
        };
        let path = self.register(uri, &label, &root_id);
        self.save(uri, &label, &root_id);
        Ok(path)
    }

    fn save(&self, uri: &str, label: &str, root_id: &str) {
        let mut stored: Vec<Value> = std::fs::read(&self.store)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        stored.retain(|t| t["uri"].as_str() != Some(uri));
        stored.push(json!({ "uri": uri, "label": label, "rootId": root_id }));
        let _ = std::fs::write(&self.store, serde_json::to_vec(&stored).unwrap_or_default());
    }
}

fn tree_key(uri: &str) -> String {
    Sha256::digest(uri.as_bytes())
        .iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect()
}
