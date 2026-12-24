//! The patch chain: a priority-ordered set of MPQ archives, read through `benilla-mpq`, composed
//! from the `Data` folder by the client's [`ArchiveLayout`]. A read resolves a name to the
//! highest-priority archive holding it, so a patch wins; base archives carry no `(listfile)`, so
//! resolution is by name hash.
//!
//! **On `wasm32`** there is no filesystem: `Chain` is the web host's base URL (`crate::web`, the
//! Data URL scheme) and every method is a fetch. The public API is the same on both targets.

#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
use std::path::Path;

#[cfg(target_arch = "wasm32")]
use anyhow::anyhow;
#[cfg(not(target_arch = "wasm32"))]
use anyhow::{anyhow, bail};
use anyhow::{Context, Result};
#[cfg(not(target_arch = "wasm32"))]
use benilla_mpq::Archive;

use crate::locale::{self, ClientLocale};

#[cfg(not(target_arch = "wasm32"))]
/// How the client composes its patch chain from the `Data` folder. Paths are relative to `Data`,
/// `/`-separated, matched case-insensitively; [`LOCALE`] is the client's locale code.
struct ArchiveLayout {
    /// The base archives, lowest priority first.
    base: &'static [BaseArchive],
    /// Patches mounted by name above the base, lowest priority first.
    patches: &'static [&'static str],
    /// Patch globs (`?` is exactly one character). Every match mounts above [`Self::patches`],
    /// ascending by case-folded `\`-separated path.
    patch_globs: &'static [&'static str],
    /// Archives the reference mounts with a mechanism benilla does not implement: present, they
    /// fail the chain rather than be skipped.
    unsupported: &'static [&'static str],
}

#[cfg(not(target_arch = "wasm32"))]
/// One base archive of an [`ArchiveLayout`].
struct BaseArchive {
    path: &'static str,
    /// The reference fails to start without it.
    required: bool,
}

#[cfg(not(target_arch = "wasm32"))]
/// The locale placeholder in an [`ArchiveLayout`] path.
const LOCALE: &str = "{locale}";

#[cfg(not(target_arch = "wasm32"))]
const fn optional(path: &'static str) -> BaseArchive {
    BaseArchive {
        path,
        required: false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
const fn required(path: &'static str) -> BaseArchive {
    BaseArchive {
        path,
        required: true,
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// The client's layout when `Data\common.MPQ` exists (without it the client falls back to the 1.x
/// names, which no 3.3.5a install ships). The mounter walks the table from priority 63 down, so the
/// table reads highest first; this list is it reversed, the entries for that mode only. `common`,
/// `locale-*` and `speech-*` are required ("Failed to open archive"); the rest are skipped when
/// missing. Patches start at 64: `patch-<loc>.MPQ`, `patch.MPQ`, then both globs' matches by full
/// path, sorted descending with `strnicmp` and mounted walking backwards.
const LAYOUT: ArchiveLayout = ArchiveLayout {
    base: &[
        optional("{locale}/lichking-speech-{locale}.MPQ"),
        optional("{locale}/expansion-speech-{locale}.MPQ"),
        optional("{locale}/lichking-locale-{locale}.MPQ"),
        optional("{locale}/expansion-locale-{locale}.MPQ"),
        required("{locale}/speech-{locale}.MPQ"),
        required("{locale}/locale-{locale}.MPQ"),
        optional("common-2.MPQ"),
        required("common.MPQ"),
        optional("lichking.MPQ"),
        optional("expansion.MPQ"),
    ],
    patches: &["{locale}/patch-{locale}.MPQ", "patch.MPQ"],
    patch_globs: &["patch-?.MPQ", "{locale}/patch-{locale}-?.MPQ"],
    // Mounted above the patches and overlaid into each of them.
    unsupported: &["alternate.MPQ"],
};

/// One entry from a chain listing: an internal path and its uncompressed size.
pub struct ChainEntry {
    pub name: String,
    pub size: u64,
}

/// A priority-ordered patch chain of MPQ archives (`Clone + Send + Sync`; reads are `&self` and lock-free).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct Chain {
    /// Ascending priority: later archives win.
    archives: Vec<Archive>,
    /// The locale the archives run as, which picks the DBC string slot ([`Chain::read`]).
    locale: ClientLocale,
}

/// The web build's `Chain`: no archives, just the web host's `/data` base URL every method fetches
/// against (see the module header). `read` answers from the page's data store when the bytes were
/// fetched ahead (`crate::web::resident`), else by a synchronous XHR, which the store learns so
/// the next visit fetches that name ahead too.
///
/// **`contains` answers from the whole chain's name index**, fetched once from `/data/__index`
/// on the first ask and shared by every `Chain` (`crate::web::index_has`). Measured on world entry (2026-08-31): the UI's texture probes asked
/// `contains` **2,145 times** in one entry — the same dozen chat-border and dialog icons over and
/// over, per region per resolve — and each ask was a synchronous `HEAD`, which the browser does
/// not serve from a `GET`-warmed cache. At 100 ms RTT that was ~125 s of a frozen tab, after every
/// other read had been prefetched. One 4.9 MB name list, parsed once, answers all of them from
/// memory; the `HEAD` stays only as the fallback for a host whose index route fails.
#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
pub struct Chain {
    base: String,
}

#[cfg(not(target_arch = "wasm32"))]
/// Whether `path` matches `pattern` as the reference's `FindFirstFileW` glob does: any case, `?` exactly one character other than a separator, so `patch-10.MPQ`
/// never matches `patch-?.MPQ`.
fn glob_match(pattern: &str, path: &str) -> bool {
    pattern.len() == path.len()
        && pattern
            .bytes()
            .zip(path.bytes())
            .all(|(p, c)| (p == b'?' && c != b'/') || p.eq_ignore_ascii_case(&c))
}

#[cfg(not(target_arch = "wasm32"))]
/// The reference's mount order over a `Data` listing, ascending priority: `layout`'s base
/// archives, its named patches, then every patch-glob match by case-folded `\`-separated path
/// (the reference sorts descending with `strnicmp` and walks backwards). `files` are
/// paths relative to `Data`, `/`-separated; they match case-insensitively and come back as found
/// on disk. A missing required archive, or a present unsupported one, is an error.
fn mount_order(layout: &ArchiveLayout, files: &[String], locale: &str) -> Result<Vec<String>> {
    let named = |p: &str| p.replace(LOCALE, locale);
    let find = |want: &str| {
        let want = named(want);
        files
            .iter()
            .find(|f| f.eq_ignore_ascii_case(&want))
            .cloned()
    };
    if let Some(found) = layout.unsupported.iter().find_map(|u| find(u)) {
        bail!("{found} is mounted by a mechanism benilla does not implement");
    }
    let mut order = Vec::new();
    for base in layout.base {
        match find(base.path) {
            Some(found) => order.push(found),
            None if base.required => bail!("the required archive {} is missing", named(base.path)),
            None => {}
        }
    }
    order.extend(layout.patches.iter().filter_map(|p| find(p)));
    let globs: Vec<String> = layout.patch_globs.iter().map(|g| named(g)).collect();
    let mut patches: Vec<String> = files
        .iter()
        .filter(|f| globs.iter().any(|g| glob_match(g, f)))
        .cloned()
        .collect();
    patches.sort_by_key(|f| f.replace('/', "\\").to_ascii_lowercase());
    order.extend(patches);
    Ok(order)
}

#[cfg(not(target_arch = "wasm32"))]
/// The names in `dir` of the entries that are files (`want_files`) or folders, sorted, as
/// `read_dir` order is arbitrary and case-variant ties must resolve deterministically.
fn list(dir: &Path, want_files: bool) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .with_context(|| format!("listing {}", dir.display()))?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            // `path().is_file()` follows symlinks (`read_dir`'s file_type doesn't).
            let path = entry.path();
            let keep = if want_files {
                path.is_file()
            } else {
                path.is_dir()
            };
            keep.then(|| entry.file_name())
        })
        .filter_map(|name| name.into_string().ok())
        .collect();
    names.sort();
    Ok(names)
}

/// The locale folder of a `Data` directory: the subfolder `Chain::open` mounts the locale archives
/// from, which is also the loose-file alternate (`Data\<locale>\`).
#[cfg(not(target_arch = "wasm32"))]
pub fn data_locale(path: &Path) -> Result<String> {
    resolve_data_locale(path, locale::wanted()).map(str::to_string)
}

/// On the page the locale is the web host's: it answers `GET /data/__locale` from its own `Data`
/// folder through the same [`data_locale`] the native client asks.
#[cfg(target_arch = "wasm32")]
pub fn data_locale(_path: &Path) -> Result<String> {
    // The page fetches it ahead with the boot set; else one synchronous request.
    let bytes = match crate::web::resident("__locale", false) {
        Some(bytes) => bytes,
        None => crate::web::fetch_sync(&format!("{}/__locale", crate::web::data_base()))
            .map_err(|e| anyhow!("fetching the data locale: {e}"))?,
    };
    let locale = String::from_utf8(bytes).context("the data locale is not UTF-8")?;
    Ok(locale.trim().to_string())
}

#[cfg(not(target_arch = "wasm32"))]
/// A `Data` directory's files, its subfolders' as `dir/file`, and its subfolders.
fn data_listing(path: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let mut files = list(path, true)?;
    let dirs = list(path, false)?;
    for dir in &dirs {
        files.extend(
            list(&path.join(dir), true)?
                .into_iter()
                .map(|f| format!("{dir}/{f}")),
        );
    }
    Ok((files, dirs))
}

#[cfg(not(target_arch = "wasm32"))]
/// A `Data` directory's listing, the folder a `locale` CVar value of `wanted` mounts, and that
/// folder's [`mount_order`].
fn plan(path: &Path, wanted: &str) -> Result<(Vec<String>, &'static str, Vec<String>)> {
    let wrong_install = || format!("{} is not a 3.3.5a (12340) Data folder", path.display());
    let (files, _) = data_listing(path)?;
    let folder = locale::resolve(&files, wanted)
        .context("no locale folder holds the locale archives")
        .with_context(wrong_install)?;
    let order = mount_order(&LAYOUT, &files, folder).with_context(wrong_install)?;
    Ok((files, folder, order))
}

/// The archives [`Chain::open_locale`] mounts from the `Data` directory `path` for a `locale`
/// CVar value of `wanted`, as paths relative to `path` (`/`-separated, as found on disk), lowest
/// priority first. Lists the folder; opens nothing.
#[cfg(not(target_arch = "wasm32"))]
pub fn mounted_archives(path: &Path, wanted: &str) -> Result<Vec<String>> {
    plan(path, wanted).map(|(_, _, order)| order)
}

/// The locale folders of the `Data` directory `path`, those holding `<loc>/locale-<loc>.MPQ`, in
/// the client's table order (`0x402d50`, `0xad3028`).
#[cfg(not(target_arch = "wasm32"))]
pub fn data_locales(path: &Path) -> Result<Vec<&'static str>> {
    let (files, _) = data_listing(path)?;
    Ok(locale::existing(&files))
}

/// The locale folder a `locale` CVar value of `wanted` mounts from the `Data` directory `path`:
/// itself when it exists, else the next existing one in table order (`0x402d50`).
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_data_locale(path: &Path, wanted: &str) -> Result<&'static str> {
    let (files, _) = data_listing(path)?;
    locale::resolve(&files, wanted).context("no locale folder holds the locale archives")
}

#[cfg(not(target_arch = "wasm32"))]
impl Chain {
    /// Open a `Data` directory's archives in the client's [`mount_order`] for the `locale` CVar, or
    /// a single `.MPQ` file.
    ///
    /// Deviation: an archive that fails to open is an error, where the reference logs
    /// `"Failed to open archive"` and goes on, because a skipped corrupt archive surfaces only as
    /// missing files far downstream.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_locale(path, locale::wanted())
    }

    /// [`Chain::open`] for a `locale` CVar value of the caller's.
    pub fn open_locale(path: &Path, wanted: &str) -> Result<Self> {
        if !path.is_dir() {
            let archive =
                Archive::open(path).with_context(|| format!("opening MPQ {}", path.display()))?;
            return Ok(Self {
                archives: vec![archive],
                locale: ClientLocale::lone_archive(),
            });
        }
        Self::open_shared(path, wanted, &mut std::collections::HashMap::new())
    }

    /// [`Chain::open_locale`] for each of `wanted`, in order, each with its own result, opening an
    /// archive two chains mount (the shared `common.MPQ`, `patch.MPQ`, …) once: the chains hold
    /// one handle to it.
    pub fn open_locales(path: &Path, wanted: &[&str]) -> Vec<Result<Self>> {
        let mut opened = std::collections::HashMap::new();
        wanted
            .iter()
            .map(|w| Self::open_shared(path, w, &mut opened))
            .collect()
    }

    /// [`Chain::open_locale`] over a `Data` directory, taking each archive from `opened` (by
    /// case-folded relative path) when an earlier chain opened it.
    fn open_shared(
        path: &Path,
        wanted: &str,
        opened: &mut std::collections::HashMap<String, Archive>,
    ) -> Result<Self> {
        if !path.is_dir() {
            return Self::open_locale(path, wanted);
        }
        let (files, folder, order) = plan(path, wanted)?;
        let mut archives = Vec::new();
        for name in order {
            let key = name.to_ascii_lowercase();
            let archive = match opened.get(&key) {
                Some(archive) => archive.clone(),
                None => {
                    let mpq = path.join(&name);
                    let archive = Archive::open(&mpq)
                        .with_context(|| format!("opening {}", mpq.display()))?;
                    opened.insert(key, archive.clone());
                    archive
                }
            };
            archives.push(archive);
        }
        if archives.is_empty() {
            bail!("no known 3.3.5a MPQs found in {}", path.display());
        }
        let mut chain = Self {
            archives,
            locale: ClientLocale::lone_archive(),
        };
        // Read through the chain the way the client's profile reader goes through its file layer.
        let ini = chain.read("Wow.ini").ok();
        chain.locale = ClientLocale::from_ini(folder, locale::existing(&files), ini.as_deref());
        Ok(chain)
    }

    /// The locale these archives run as.
    pub fn locale(&self) -> &ClientLocale {
        &self.locale
    }

    /// The highest-priority archive with an entry for `name`, a delete marker included, as a
    /// tombstone shadows every lower copy: check [`Archive::is_delete_marker`] for a readable file.
    fn resolve(&self, name: &str) -> Option<&Archive> {
        self.archives.iter().rev().find(|a| a.contains(name))
    }

    /// The mounted archives' paths, lowest priority first.
    pub fn archive_paths(&self) -> impl Iterator<Item = &Path> {
        self.archives.iter().map(Archive::path)
    }

    /// Whether `name` (`/` or `\`, any case) is a readable file, not a delete marker.
    pub fn contains(&self, name: &str) -> bool {
        self.resolve(name)
            .is_some_and(|a| !a.is_delete_marker(name))
    }

    /// The path of the archive `name` resolves to, for debugging and extraction.
    pub fn find_file_archive(&self, name: &str) -> Option<&Path> {
        self.resolve(name).map(|a| a.path())
    }

    /// Read a file by internal path (`/` or `\`) from its winning archive.
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let archive = self.archive_for(name)?;
        let mut bytes = archive
            .read_file(name)
            .with_context(|| format!("reading {name} from {}", archive.path().display()))?;
        locale::localize_dbc(name, &mut bytes, self.locale.index);
        Ok(bytes)
    }

    /// The archive `name` reads from, as a cheap handle: a caller holding the chain behind a lock
    /// looks the file up under it and reads (`Archive::open_file`) after releasing it. No I/O.
    pub fn archive_for(&self, name: &str) -> Result<Archive> {
        let archive = self
            .resolve(name)
            .ok_or_else(|| anyhow!("file not in patch chain: {name}"))?;
        // A tombstone deletes the path from the composite: not found, never a stale lower copy.
        if archive.is_delete_marker(name) {
            bail!(
                "file deleted from patch chain: {name} (tombstoned by {})",
                archive.path().display()
            );
        }
        Ok(archive.clone())
    }

    /// `&mut` alias of [`Chain::read`] for call sites that thread a `&mut Chain`.
    pub fn read_file(&mut self, name: &str) -> Result<Vec<u8>> {
        self.read(name)
    }

    /// The chain's named files with sizes, for development and extraction; a file in no listfile
    /// (most of `texture.MPQ`) is readable by name but not listed. Unions every archive's
    /// `(listfile)`, as each names only its own files; sizes come from the winning archive.
    pub fn list(&self) -> Result<Vec<ChainEntry>> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for archive in &self.archives {
            let Ok(listfile) = archive.read_file("(listfile)") else {
                continue;
            };
            for raw in String::from_utf8_lossy(&listfile).split([';', '\r', '\n']) {
                let name = raw.trim();
                // Dedupe the way MPQ hashing compares names: any case, `/` and `\` alike.
                if name.is_empty() || !seen.insert(name.replace('/', "\\").to_ascii_lowercase()) {
                    continue;
                }
                if let Some(a) = self.resolve(name) {
                    // A tombstoned path is not a file in the composite.
                    if a.is_delete_marker(name) {
                        continue;
                    }
                    out.push(ChainEntry {
                        name: name.to_string(),
                        size: a.file_size(name).unwrap_or(0) as u64,
                    });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(target_arch = "wasm32")]
impl Chain {
    /// Open the chain against the web host at `crate::web::data_base()`. `path` is accepted only
    /// to keep the signature identical to the native target's (call sites pass `wow_data()`, which
    /// on wasm is always `/data` — see `install::wow_data`) — it names nothing real on the web,
    /// where every chain file lives behind one HTTP origin, not a directory.
    ///
    /// Unlike the native path, this never fails: there is no directory to fail to list or archive
    /// to fail to open at open time. A web host that is down or missing a file only surfaces on
    /// the first `read`/`contains` call, same as a native disk read surfaces a missing file lazily
    /// too (it's just that native's redundant-archive check happens to run eagerly here).
    pub fn open(_path: &Path) -> Result<Self> {
        Ok(Self {
            base: crate::web::data_base(),
        })
    }

    /// The chain file's Data URL scheme address — the client half of the Lane A ↔ Lane H contract,
    /// spelled by its index key so every spelling of a name is one cache entry.
    fn url_for(&self, name: &str) -> String {
        format!(
            "{}/{}{}",
            self.base,
            crate::web::encode_name(&crate::web::index_key(name)),
            crate::web::version_query()
        )
    }

    /// The locale the web host's archives run as.
    pub fn locale(&self) -> &ClientLocale {
        locale::client_locale()
    }

    /// Whether the web host has `name` — from the name index when it loaded, else a `HEAD`
    /// request (no body).
    pub fn contains(&self, name: &str) -> bool {
        match crate::web::index_has(name) {
            Some(has) => has,
            None => crate::web::exists_sync(&self.url_for(name)),
        }
    }

    /// No archive *files* exist on the web target — everything is served from the one web-host
    /// origin, so there is nothing more specific than `contains` to report.
    pub fn find_file_archive(&self, _name: &str) -> Option<&Path> {
        None
    }

    /// Read a file by internal path (accepts `/` or `\`): from the page's data store when the
    /// bytes were fetched ahead, else via a blocking `GET` — see `crate::web::fetch_sync` for why
    /// this is synchronous. The error wording on a missing file matches the native path's
    /// (`"file not in patch chain: {name}"`) so a caller that matches on that text — there are
    /// some — behaves the same on both targets.
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        // Boot-manifest capture; a no-op unless the page armed it.
        crate::web::trace(name);
        // A name the index says is absent is a 404 round trip saved — the same answer, and the
        // sprite-candidate walk (`Foo.blp`, then `Foo.tga`) asks for absent names by design.
        if crate::web::index_has(name) == Some(false) {
            return Err(anyhow!("file not in patch chain: {name}"));
        }
        if let Some(bytes) = crate::web::resident(name, false) {
            return Ok(bytes);
        }
        crate::web::fetch_sync(&self.url_for(name)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow!("file not in patch chain: {name}")
            } else {
                anyhow!("fetching {name} from web host: {e}")
            }
        })
    }

    /// The URL a [`Chain::read`] of `name` would `GET`, or `None` when the name index already
    /// says the chain has no such file — the same answer `read` gives, without the round trip.
    ///
    /// This exists so a caller that must not block the frame can run the fetch **itself**,
    /// asynchronously, instead of going through `read`'s synchronous `XMLHttpRequest`: the chain
    /// lock is held only to build this string and is released before the request starts, so
    /// nothing holds it across an await. `sound::web_load` is the caller — see its header for the
    /// 206 ms doorway that motivated it.
    pub fn url_for_name(&self, name: &str) -> Option<String> {
        crate::web::trace(name); // boot-manifest capture, exactly as `read` does
        if crate::web::index_has(name) == Some(false) {
            return None;
        }
        Some(self.url_for(name))
    }

    /// `&mut` alias of [`Chain::read`] — see the native impl for why this exists.
    pub fn read_file(&mut self, name: &str) -> Result<Vec<u8>> {
        self.read(name)
    }

    /// List the chain's named files via `GET /data/__index` (the Data URL scheme's third route) —
    /// a JSON array of names. Sizes aren't part of that route (dev/extract tooling is the only
    /// consumer and doesn't run on the web target), so every entry reports `size: 0`.
    pub fn list(&self) -> Result<Vec<ChainEntry>> {
        let bytes = crate::web::fetch_sync(&format!("{}/__index", self.base))
            .map_err(|e| anyhow!("fetching chain index: {e}"))?;
        let names: Vec<String> =
            serde_json::from_slice(&bytes).context("parsing chain index JSON")?;
        Ok(names
            .into_iter()
            .map(|name| ChainEntry { name, size: 0 })
            .collect())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn wotlk() -> &'static ArchiveLayout {
        &LAYOUT
    }

    #[test]
    fn patch_glob_matches_exactly_one_character_case_insensitively() {
        let is_patch_glob_match = |name| glob_match("patch-?.MPQ", name);
        assert!(is_patch_glob_match("patch-2.MPQ"));
        assert!(is_patch_glob_match("patch-3.MPQ"));
        assert!(is_patch_glob_match("PATCH-A.mpq"));
        assert!(!is_patch_glob_match("patch-.MPQ"));
        assert!(!is_patch_glob_match("patch-10.MPQ"));
        assert!(!is_patch_glob_match("patch-33.MPQ"));
        assert!(!is_patch_glob_match("patch.MPQ"));
        assert!(!is_patch_glob_match("patch-2.MPQ.bak"));
        assert!(!is_patch_glob_match("mypatch-2.MPQ"));
        assert!(!glob_match("a?b", "a/b"));
    }

    /// The `wotlk-original` install's `Data` listing, the locale folder's loose files included.
    fn wotlk_install() -> Vec<String> {
        owned(&[
            "common-2.MPQ",
            "common.MPQ",
            "expansion.MPQ",
            "lichking.MPQ",
            "patch-2.MPQ",
            "patch-3.MPQ",
            "patch.MPQ",
            "enUS/backup-enUS.MPQ",
            "enUS/base-enUS.MPQ",
            "enUS/expansion-locale-enUS.MPQ",
            "enUS/expansion-speech-enUS.MPQ",
            "enUS/lichking-locale-enUS.MPQ",
            "enUS/lichking-speech-enUS.MPQ",
            "enUS/locale-enUS.MPQ",
            "enUS/patch-enUS-2.MPQ",
            "enUS/patch-enUS-3.MPQ",
            "enUS/patch-enUS.MPQ",
            "enUS/realmlist.wtf",
            "enUS/speech-enUS.MPQ",
        ])
    }

    #[test]
    fn wotlk_mount_order_is_the_reference_s() {
        let files = wotlk_install();
        assert_eq!(
            mount_order(wotlk(), &files, "enUS").unwrap(),
            owned(&[
                "enUS/lichking-speech-enUS.MPQ",
                "enUS/expansion-speech-enUS.MPQ",
                "enUS/lichking-locale-enUS.MPQ",
                "enUS/expansion-locale-enUS.MPQ",
                "enUS/speech-enUS.MPQ",
                "enUS/locale-enUS.MPQ",
                "common-2.MPQ",
                "common.MPQ",
                "lichking.MPQ",
                "expansion.MPQ",
                "enUS/patch-enUS.MPQ",
                "patch.MPQ",
                // `data\enus\…` sorts below `data\patch-…`, so the locale patches lose to these.
                "enUS/patch-enUS-2.MPQ",
                "enUS/patch-enUS-3.MPQ",
                "patch-2.MPQ",
                "patch-3.MPQ",
            ])
        );
    }

    #[test]
    fn wotlk_patch_sort_is_by_full_path_so_the_locale_name_decides() {
        // `data\rurU\…` sorts above `data\patch-…`: the reference's sort, not a locale rule.
        let files = owned(&[
            "common.MPQ",
            "patch-2.MPQ",
            "ruRU/locale-ruRU.MPQ",
            "ruRU/speech-ruRU.MPQ",
            "ruRU/patch-ruRU-2.MPQ",
        ]);
        let order = mount_order(wotlk(), &files, "ruRU").unwrap();
        assert_eq!(
            order[order.len() - 2..],
            owned(&["patch-2.MPQ", "ruRU/patch-ruRU-2.MPQ"])
        );
    }

    #[test]
    fn wotlk_fails_on_a_missing_required_archive() {
        let files: Vec<String> = wotlk_install()
            .into_iter()
            .filter(|f| f != "common.MPQ")
            .collect();
        let err = mount_order(wotlk(), &files, "enUS").unwrap_err();
        assert!(err.to_string().contains("common.MPQ"), "{err}");
    }

    #[test]
    fn wotlk_skips_a_missing_optional_archive() {
        let files: Vec<String> = wotlk_install()
            .into_iter()
            .filter(|f| f != "lichking.MPQ")
            .collect();
        let order = mount_order(wotlk(), &files, "enUS").unwrap();
        assert!(!order.iter().any(|f| f == "lichking.MPQ"));
    }

    #[test]
    fn wotlk_fails_on_alternate_mpq_rather_than_skip_it() {
        let mut files = wotlk_install();
        files.push("Alternate.MPQ".into());
        assert!(mount_order(wotlk(), &files, "enUS").is_err());
    }

    #[test]
    fn a_1_x_data_folder_is_not_a_3_3_5a_one() {
        let files = owned(&["dbc.MPQ", "patch.MPQ", "patch-2.MPQ"]);
        assert!(mount_order(wotlk(), &files, "enUS").is_err());
    }
}
