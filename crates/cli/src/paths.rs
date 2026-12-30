// SPDX-License-Identifier: Apache-2.0
//! Path security: canonical roots, containment checks, registry key validation.
//! Symlinks/junctions resolve via `canonicalize`, so an escape through a link
//! never compares equal to (or under) the registered root.

use std::io;
use std::path::{Path, PathBuf};

/// Config dir for the registry. `RILTRA_HOME` (used by tests) points at the
/// directory itself; otherwise the OS per-user config location applies.
pub fn config_dir() -> PathBuf {
    if let Ok(h) = std::env::var("RILTRA_HOME") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let mut p = PathBuf::from(appdata);
        p.push("riltra");
        return p;
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        let mut p = PathBuf::from(home);
        p.push(".config");
        p.push("riltra");
        return p;
    }
    let mut p = std::env::temp_dir();
    p.push("riltra");
    p
}

/// Pure override form of [`config_dir`] (testable without touching env).
// shortcut: test seam today; production caller when config grows (post-M1).
#[allow(dead_code)]
pub fn config_dir_from(home_override: Option<&str>) -> PathBuf {
    match home_override {
        Some(h) => {
            let mut p = PathBuf::from(h);
            p.push("riltra");
            p
        }
        None => config_dir(),
    }
}

pub fn registry_path() -> PathBuf {
    let mut p = config_dir();
    p.push("registry.json");
    p
}

/// Resolve `p` to its canonical directory form. Fails for missing paths and
/// non-directories so only real roots get registered.
pub fn canonical_root(p: &Path) -> io::Result<PathBuf> {
    let c = p.canonicalize()?;
    if c.is_dir() {
        Ok(c)
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "not a directory",
        ))
    }
}

/// True only when `candidate` resolves to the root itself or below it.
/// Missing paths and symlink escapes resolve outside (or fail) → false.
/// M1-enforced by ignore-file loading; M2 file-scoped queries reuse it.
pub fn contains(canonical_root: &Path, candidate: &Path) -> bool {
    match candidate.canonicalize() {
        Ok(c) => c == *canonical_root || c.starts_with(canonical_root),
        Err(_) => false,
    }
}

/// An open directory used as the base for relative file access.
///
/// This binds operations to the directory opened here; it does not establish
/// that this directory is the one previously registered by the caller.
pub(crate) struct BoundRoot {
    dir: cap_std::fs::Dir,
}

#[cfg(windows)]
fn windows_file_identity(file: &std::fs::File) -> io::Result<(u64, [u8; 16])> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };

    let mut info = FILE_ID_INFO::default();
    // SAFETY: file owns a live handle and info is an initialized output buffer
    // of exactly the size expected for FileIdInfo.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle().cast(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.VolumeSerialNumber == 0 || info.FileId.Identifier.iter().all(|byte| *byte == 0) {
        return Err(io::Error::other(
            "filesystem did not provide a usable file identity",
        ));
    }
    Ok((info.VolumeSerialNumber, info.FileId.Identifier))
}

#[cfg(windows)]
fn windows_verify_same_file(base: &std::fs::File, opened: &std::fs::File) -> io::Result<()> {
    if windows_file_identity(base)? != windows_file_identity(opened)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "file identity mismatch",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn windows_fat_same_file(
    first: &std::fs::File,
    second: &std::fs::File,
    filesystem: &str,
) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    if !["FAT", "FAT32", "exFAT"]
        .iter()
        .any(|known| filesystem.eq_ignore_ascii_case(known))
    {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "128-bit directory identity unavailable",
        ));
    }
    let read_identity = |file: &std::fs::File| -> io::Result<(u32, u64)> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns a live handle and info is a correctly sized output buffer.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let id = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        if info.dwVolumeSerialNumber == 0 || id == 0 {
            return Err(io::Error::other(
                "filesystem did not provide a usable directory identity",
            ));
        }
        Ok((info.dwVolumeSerialNumber, id))
    };
    Ok(read_identity(first)? == read_identity(second)?)
}

#[cfg(windows)]
fn windows_filesystem_name(file: &std::fs::File) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;

    let mut name = [0u16; 64];
    // SAFETY: file owns a live handle; name is a writable buffer, and the
    // unused optional outputs are null as permitted by the API.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle().cast(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let end = name
        .iter()
        .position(|c| *c == 0)
        .ok_or_else(|| io::Error::other("filesystem name is not terminated"))?;
    String::from_utf16(&name[..end]).map_err(|_| io::Error::other("invalid filesystem name"))
}

impl BoundRoot {
    pub(crate) fn open(root: &Path) -> io::Result<Self> {
        let dir = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
        Ok(Self { dir })
    }

    pub(crate) fn same_directory(&self, other: &Self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            let first = self.dir.try_clone()?.into_std_file();
            let second = other.dir.try_clone()?.into_std_file();
            match (
                windows_file_identity(&first),
                windows_file_identity(&second),
            ) {
                (Ok(a), Ok(b)) => Ok(a == b),
                _ => {
                    let first_fs = windows_filesystem_name(&first)?;
                    let second_fs = windows_filesystem_name(&second)?;
                    if !first_fs.eq_ignore_ascii_case(&second_fs) {
                        return Ok(false);
                    }
                    windows_fat_same_file(&first, &second, &first_fs)
                }
            }
        }
        #[cfg(unix)]
        {
            use cap_fs_ext::MetadataExt;
            let first = self.dir.dir_metadata()?;
            let second = other.dir.dir_metadata()?;
            if first.ino() == 0 || second.ino() == 0 {
                return Err(io::Error::other(
                    "filesystem did not provide a usable directory identity",
                ));
            }
            Ok((first.dev(), first.ino()) == (second.dev(), second.ino()))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = other;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "directory identity unavailable",
            ))
        }
    }

    /// Open the canonical path and check that a second live handle resolves to
    /// the same directory. This does not recover identity at registration time.
    pub(crate) fn open_checked(root: &Path) -> io::Result<Self> {
        let opened = Self::open(root)?;
        if canonical_root(root)? != root {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "root moved or retargeted",
            ));
        }
        let current = Self::open(root)?;
        if !opened.same_directory(&current)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "root identity changed",
            ));
        }
        Ok(opened)
    }

    pub(crate) fn open_file(&self, path: &Path) -> io::Result<std::fs::File> {
        #[cfg(windows)]
        return self.open_walk_file(path);
        #[cfg(not(windows))]
        self.dir.open(path).map(cap_std::fs::File::into_std)
    }

    pub(crate) fn entries(&self) -> io::Result<cap_std::fs::ReadDir> {
        self.dir.entries()
    }

    pub(crate) fn open_child_dir(&self, name: &std::ffi::OsStr) -> io::Result<Self> {
        #[cfg(not(windows))]
        use cap_fs_ext::DirExt;
        use std::path::Component;

        let mut components = Path::new(name).components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid directory name",
            ));
        }
        #[cfg(windows)]
        return windows_open_child(&self.dir, name, true)
            .map(cap_std::fs::Dir::from_std_file)
            .map(|dir| Self { dir });
        #[cfg(not(windows))]
        self.dir.open_dir_nofollow(name).map(|dir| Self { dir })
    }

    pub(crate) fn open_walk_file(&self, path: &Path) -> io::Result<std::fs::File> {
        #[cfg(not(windows))]
        use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
        use std::path::Component;

        let mut dir = self.dir.try_clone()?;
        #[cfg(windows)]
        let mut held_parents = Vec::new();
        let mut components = path.components().peekable();
        while let Some(component) = components.next() {
            let Component::Normal(name) = component else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid walk path",
                ));
            };
            if components.peek().is_none() {
                #[cfg(windows)]
                return windows_open_child(&dir, name, false);
                #[cfg(not(windows))]
                {
                    let mut options = cap_std::fs::OpenOptions::new();
                    options.read(true).follow(FollowSymlinks::No);
                    return dir
                        .open_with(name, &options)
                        .map(cap_std::fs::File::into_std);
                }
            }
            #[cfg(windows)]
            {
                let next = cap_std::fs::Dir::from_std_file(windows_open_child(&dir, name, true)?);
                held_parents.push(dir);
                dir = next;
            }
            #[cfg(not(windows))]
            {
                dir = dir.open_dir_nofollow(name)?;
            }
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty walk path",
        ))
    }

    pub(crate) fn read_walk_limited(&self, path: &Path, limit: u64) -> io::Result<Vec<u8>> {
        use std::io::Read;

        let file = self.open_walk_file(path)?;
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    pub(crate) fn walk_metadata(&self, path: &Path) -> io::Result<std::fs::Metadata> {
        self.open_walk_file(path)?.metadata()
    }

    pub(crate) fn walk_may_exist(&self, path: &Path) -> bool {
        match self.dir.symlink_metadata(path) {
            Ok(_) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(_) => true,
        }
    }
}

/// Open one filesystem component relative to an existing directory handle.
/// Only disk files and directories without reparse points are accepted.
#[cfg(windows)]
fn windows_open_child(
    parent: &cap_std::fs::Dir,
    name: &std::ffi::OsStr,
    directory: bool,
) -> io::Result<std::fs::File> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        NtCreateFile, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN,
        FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
    };
    use windows_sys::Win32::Foundation::{RtlNtStatusToDosError, UNICODE_STRING};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileType, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_READ_DATA, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
        SYNCHRONIZE,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid component",
        ));
    }
    let wide: Vec<u16> = name.encode_wide().collect();
    if wide.iter().any(|c| matches!(*c, 0 | 0x2f | 0x5c)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid component",
        ));
    }
    // An alternate stream must be opened from an already-verified regular
    // base file, so stream parsing cannot cause a link to be followed.
    let stream_start = wide.iter().position(|&c| c == b':' as u16);
    if directory && stream_start.is_some() || stream_start == Some(0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid component",
        ));
    }
    let base_file = if let Some(index) = stream_start {
        let base = std::ffi::OsString::from_wide(&wide[..index]);
        Some(windows_open_child(parent, &base, false)?)
    } else {
        None
    };
    let relative_name = &wide[stream_start.unwrap_or(0)..];
    let length: u16 = relative_name
        .len()
        .checked_mul(2)
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "component too long"))?;
    let name = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: relative_name.as_ptr().cast_mut(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: base_file
            .as_ref()
            .map_or_else(|| parent.as_raw_handle(), |f| f.as_raw_handle())
            .cast(),
        ObjectName: &name,
        ..Default::default()
    };
    let mut status_block = IO_STATUS_BLOCK::default();
    let mut handle = std::ptr::null_mut();
    let sharing =
        FILE_SHARE_READ | FILE_SHARE_WRITE | if directory { 0 } else { FILE_SHARE_DELETE };
    let options = FILE_OPEN_REPARSE_POINT
        | FILE_SYNCHRONOUS_IO_NONALERT
        | if directory {
            FILE_DIRECTORY_FILE
        } else {
            FILE_NON_DIRECTORY_FILE
        };
    // SAFETY: parent and the UTF-16 name remain alive throughout the call;
    // output pointers are initialized, and ownership of a successful handle is
    // transferred exactly once into File below.
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &attributes,
            &mut status_block,
            std::ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            sharing,
            FILE_OPEN,
            options,
            std::ptr::null(),
            0,
        )
    };
    if status < 0 {
        // SAFETY: translating an NTSTATUS does not dereference any pointers.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    if handle.is_null() {
        return Err(io::Error::other("Windows returned no file handle"));
    }
    // SAFETY: NtCreateFile returned success and supplied an owned file handle.
    let file = unsafe { std::fs::File::from_raw_handle(handle.cast()) };
    // SAFETY: file owns a live handle for the duration of this call.
    let disk = unsafe { GetFileType(file.as_raw_handle().cast()) } == FILE_TYPE_DISK;
    let metadata = file.metadata()?;
    if !disk
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular filesystem entry",
        ));
    }
    if let Some(base) = &base_file {
        windows_verify_same_file(base, &file)?;
    }
    Ok(file)
}

/// First regular file named `name` plus one of `exts`, searched in `dirs` in
/// order (each location tries every extension). Only existence is checked;
/// nothing is executed.
pub fn find_executable_in(name: &str, dirs: &[PathBuf], exts: &[&str]) -> Option<PathBuf> {
    dirs.iter().find_map(|dir| {
        exts.iter()
            .map(|ext| dir.join(format!("{name}{ext}")))
            .find(|candidate| is_regular_file(candidate))
            .or_else(|| {
                if cfg!(windows) {
                    case_insensitive_match(dir, name, exts)
                } else {
                    None
                }
            })
    })
}

/// True when `path` resolves to a regular file (existence only, never opened).
pub fn is_regular_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// Windows fallback for directories whose entry names differ only in case
/// from the requested name (exact candidates were already tried).
fn case_insensitive_match(dir: &Path, name: &str, exts: &[&str]) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    exts.iter().find_map(|ext| {
        let wanted = format!("{name}{ext}").to_ascii_lowercase();
        entries
            .iter()
            .find(|path| {
                path.file_name()
                    .is_some_and(|f| f.to_string_lossy().to_ascii_lowercase() == wanted)
                    && is_regular_file(path)
            })
            .cloned()
    })
}

/// Directories listed in `PATH`, in order.
pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

/// Registry keys are plain names: no separators, dots, controls, or empties.
pub fn validate_name(name: &str) -> bool {
    !(name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 128
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.chars().any(|c| c.is_control()))
}

#[cfg(test)]
mod tests {
    use super::{canonical_root, config_dir_from, contains, find_executable_in, validate_name};
    use crate::testutil::tmpdir;

    /// The symlink boundary tests return early when the OS refuses symlinks.
    /// That is tolerable on a developer machine, never on a CI runner.
    #[test]
    fn ci_runner_can_create_symlinks() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let dir = tmpdir("ci-symlinks");
        std::fs::write(dir.join("target"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("target"), dir.join("file-link")).unwrap();
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(dir.join("target"), dir.join("file-link")).unwrap();
            std::os::windows::fs::symlink_dir(&dir, dir.join("dir-link")).unwrap();
            std::fs::remove_dir(dir.join("dir-link")).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_reads_regular_file() {
        use std::io::Read;

        let dir = tmpdir("bound-root-file");
        std::fs::write(dir.join("entry.txt"), b"inside").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let mut file = root.open_file(std::path::Path::new("entry.txt")).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"inside");
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_compares_live_directory_identities() {
        let first_dir = tmpdir("bound-root-id-a").canonicalize().unwrap();
        let second_dir = tmpdir("bound-root-id-b").canonicalize().unwrap();
        let first = super::BoundRoot::open(&first_dir).unwrap();
        let reopened = super::BoundRoot::open(&first_dir).unwrap();
        let second = super::BoundRoot::open(&second_dir).unwrap();
        let checked = super::BoundRoot::open_checked(&first_dir).unwrap();
        assert!(first.same_directory(&reopened).unwrap());
        assert!(first.same_directory(&checked).unwrap());
        assert!(!first.same_directory(&second).unwrap());
        #[cfg(windows)]
        {
            let a = first.dir.try_clone().unwrap().into_std_file();
            let a_again = reopened.dir.try_clone().unwrap().into_std_file();
            let b = second.dir.try_clone().unwrap().into_std_file();
            assert!(super::windows_fat_same_file(&a, &a_again, "FAT32").unwrap());
            assert!(!super::windows_fat_same_file(&a, &b, "FAT32").unwrap());
            assert!(super::windows_fat_same_file(&a, &a_again, "ReFS").is_err());
        }
        drop((first, reopened, second, checked));
        let temp = std::env::temp_dir().canonicalize().unwrap();
        assert!(first_dir.starts_with(&temp) && second_dir.starts_with(&temp));
        std::fs::remove_dir_all(first_dir).unwrap();
        std::fs::remove_dir_all(second_dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn bound_root_reads_existing_reserved_windows_names() {
        use std::io::Read;

        let dir = tmpdir("bound-root-reserved").canonicalize().unwrap();
        std::fs::create_dir(dir.join("con")).unwrap();
        std::fs::write(dir.join("con").join("nul.py"), b"inside").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        for path in ["con/nul.py", "con\\nul.py"] {
            let mut bytes = Vec::new();
            root.open_walk_file(std::path::Path::new(path))
                .unwrap()
                .read_to_end(&mut bytes)
                .unwrap();
            assert_eq!(bytes, b"inside");
        }
        let mut bytes = Vec::new();
        root.open_file(std::path::Path::new("con/nul.py"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"inside");
        drop(root);
        assert!(dir.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn bound_root_reads_existing_alternate_data_stream() {
        use std::io::Read;

        let dir = tmpdir("bound-root-stream").canonicalize().unwrap();
        std::fs::write(dir.join("entry.txt"), b"default").unwrap();
        std::fs::write(dir.join("entry.txt:notes"), b"stream").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let mut bytes = Vec::new();
        root.open_file(std::path::Path::new("entry.txt:notes"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"stream");
        drop(root);
        assert!(dir.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn file_identity_distinguishes_files_and_matches_stream_to_base() {
        let dir = tmpdir("bound-root-file-id").canonicalize().unwrap();
        std::fs::write(dir.join("entry.txt"), b"default").unwrap();
        std::fs::write(dir.join("entry.txt:notes"), b"stream").unwrap();
        std::fs::write(dir.join("other.txt"), b"other").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let base = root.open_file(std::path::Path::new("entry.txt")).unwrap();
        let stream = root
            .open_file(std::path::Path::new("entry.txt:notes"))
            .unwrap();
        let other = root.open_file(std::path::Path::new("other.txt")).unwrap();
        let base_id = super::windows_file_identity(&base).unwrap();
        assert_eq!(base_id, super::windows_file_identity(&stream).unwrap());
        assert_ne!(base_id, super::windows_file_identity(&other).unwrap());
        assert!(super::windows_verify_same_file(&base, &stream).is_ok());
        assert!(super::windows_verify_same_file(&base, &other).is_err());
        drop((base, stream, other, root));
        assert!(dir.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_walk_reads_nested_regular_file() {
        use std::io::Read;

        let dir = tmpdir("bound-root-walk");
        std::fs::create_dir(dir.join("nested")).unwrap();
        std::fs::write(dir.join("nested").join("entry.txt"), b"inside").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let mut file = root
            .open_walk_file(std::path::Path::new("nested/entry.txt"))
            .unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"inside");
        drop(file);
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_walk_read_caps_input() {
        let dir = tmpdir("bound-root-read-limit");
        std::fs::write(dir.join("entry.txt"), b"abcdefghijklmnop").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let bytes = root
            .read_walk_limited(std::path::Path::new("entry.txt"), 8)
            .unwrap();
        assert_eq!(bytes, b"abcdefghi");
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_walk_reports_metadata_and_missing_entry() {
        let dir = tmpdir("bound-root-metadata");
        std::fs::write(dir.join("entry.txt"), b"inside").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        assert_eq!(
            root.walk_metadata(std::path::Path::new("entry.txt"))
                .unwrap()
                .len(),
            6
        );
        assert!(root.walk_may_exist(std::path::Path::new("entry.txt")));
        assert!(!root.walk_may_exist(std::path::Path::new("missing.txt")));
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_lists_opened_child_directory() {
        let dir = tmpdir("bound-root-entries");
        std::fs::create_dir(dir.join("nested")).unwrap();
        std::fs::write(dir.join("nested").join("entry.txt"), b"inside").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        let child = root.open_child_dir(std::ffi::OsStr::new("nested")).unwrap();
        let names: Vec<_> = child
            .entries()
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from("entry.txt")]);
        drop(child);
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_walk_does_not_follow_directory_link() {
        let dir = tmpdir("bound-root-walk-link");
        let target = dir.join("actual");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("entry.txt"), b"inside").unwrap();
        let link = dir.join("linked");
        assert!(
            crate::testutil::link_dir(&target, &link),
            "directory link fixture unavailable"
        );
        let canonical_target = target.canonicalize().unwrap();
        assert!(super::BoundRoot::open_checked(&canonical_target).is_ok());
        assert!(super::BoundRoot::open_checked(&link).is_err());
        let root = super::BoundRoot::open(&dir).unwrap();
        assert!(root
            .open_walk_file(std::path::Path::new("actual/entry.txt"))
            .is_ok());
        assert!(root
            .open_walk_file(std::path::Path::new("linked/entry.txt"))
            .is_err());
        drop(root);
        assert!(dir
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        #[cfg(windows)]
        std::fs::remove_dir(&link).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(&link).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bound_root_requires_relative_contained_path() {
        let parent = tmpdir("bound-root-relative");
        let dir = parent.join("root");
        std::fs::create_dir(&dir).unwrap();
        let inside = dir.join("entry.txt");
        let sibling = parent.join("sibling.txt");
        std::fs::write(&inside, b"inside").unwrap();
        std::fs::write(&sibling, b"sibling").unwrap();
        let root = super::BoundRoot::open(&dir).unwrap();
        assert!(root.open_file(std::path::Path::new("entry.txt")).is_ok());
        assert!(root.open_file(&inside).is_err());
        assert!(root
            .open_file(std::path::Path::new("../sibling.txt"))
            .is_err());
        drop(root);
        assert!(parent
            .canonicalize()
            .unwrap()
            .starts_with(std::env::temp_dir().canonicalize().unwrap()));
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn bound_root_keeps_open_directory_identity() {
        use std::io::Read;

        let parent = tmpdir("bound-root-identity");
        let canonical_parent = parent.canonicalize().unwrap();
        assert!(canonical_parent.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        let original = parent.join("root");
        let moved = parent.join("moved");
        std::fs::create_dir(&original).unwrap();
        std::fs::write(original.join("entry.txt"), b"original").unwrap();
        assert!(original
            .canonicalize()
            .unwrap()
            .starts_with(&canonical_parent));
        assert_eq!(
            moved.parent().unwrap().canonicalize().unwrap(),
            canonical_parent
        );
        let root = super::BoundRoot::open(&original).unwrap();
        match std::fs::rename(&original, &moved) {
            Ok(()) => {
                std::fs::create_dir(&original).unwrap();
                std::fs::write(original.join("entry.txt"), b"replacement").unwrap();
            }
            Err(error) if cfg!(windows) && error.raw_os_error() == Some(32) => {
                assert!(original.is_dir());
                assert!(!moved.exists());
                eprintln!("Windows denied the rename while the directory handle was open");
            }
            Err(error) => panic!("cannot move the directory fixture: {error}"),
        }
        let mut file = root.open_file(std::path::Path::new("entry.txt")).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"original");
        drop(file);
        drop(root);
        std::fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn contains_accepts_root_itself_and_children() {
        let dir = tmpdir("paths-in");
        let root = canonical_root(&dir).unwrap();
        let child = dir.join("sub").join("f.txt");
        std::fs::create_dir_all(child.parent().unwrap()).unwrap();
        std::fs::write(&child, "x").unwrap();
        assert!(contains(&root, &root));
        assert!(contains(&root, &child));
    }

    #[test]
    fn contains_rejects_parent_and_sibling_escape() {
        let dir = tmpdir("paths-out");
        let root = canonical_root(&dir).unwrap();
        assert!(!contains(&root, &dir.join("..").join("evil")));
        assert!(!contains(&root, &dir.join("..")));
    }

    #[test]
    fn contains_rejects_missing_and_file_root() {
        let dir = tmpdir("paths-missing");
        let root = canonical_root(&dir).unwrap();
        assert!(!contains(&root, &dir.join("nope.txt")));
        let file = dir.join("f.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(canonical_root(&file).is_err());
    }

    #[test]
    fn contains_rejects_symlink_escape() {
        let dir = tmpdir("paths-link");
        let outside = tmpdir("paths-link-out");
        let root = canonical_root(&dir).unwrap();
        let link = dir.join("escape");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&outside, &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&outside, &link).is_ok();
        if !made {
            return; // OS refused symlinks here; nothing to prove.
        }
        assert!(!contains(&root, &link));
        assert!(!contains(&root, &link.join("x")));
    }

    #[test]
    fn config_dir_prefers_override_then_os_default() {
        let p = config_dir_from(Some("/tmp/riltra-test-home"));
        assert!(p.ends_with("riltra"));
        let d = config_dir_from(None);
        assert!(d.ends_with("riltra"));
    }

    #[test]
    fn validate_name_rejects_separators_and_dots() {
        assert!(validate_name("my-repo_1"));
        assert!(!validate_name(""));
        assert!(!validate_name("."));
        assert!(!validate_name(".."));
        assert!(!validate_name("../evil"));
        assert!(!validate_name("a/b"));
        assert!(!validate_name("a\\b"));
    }

    fn touch(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    #[test]
    fn find_executable_in_takes_first_match_in_dir_order() {
        let a = tmpdir("exe-order-a");
        let b = tmpdir("exe-order-b");
        touch(&a.join("tool"));
        touch(&b.join("tool"));
        let found = find_executable_in("tool", &[b.clone(), a], &[""]);
        assert_eq!(found, Some(b.join("tool")));
    }

    #[test]
    fn find_executable_in_ignores_directories() {
        let a = tmpdir("exe-dir-a");
        let b = tmpdir("exe-dir-b");
        std::fs::create_dir_all(a.join("tool")).unwrap();
        touch(&b.join("tool"));
        let found = find_executable_in("tool", &[a, b.clone()], &[""]);
        assert_eq!(found, Some(b.join("tool")));
    }

    #[test]
    fn find_executable_in_tries_extensions_in_order() {
        let dir = tmpdir("exe-ext");
        touch(&dir.join("tool.cmd"));
        let dirs = std::slice::from_ref(&dir);
        assert_eq!(
            find_executable_in("tool", dirs, &["", ".exe", ".cmd"]),
            Some(dir.join("tool.cmd"))
        );
        assert_eq!(find_executable_in("tool", dirs, &["", ".exe"]), None);
    }

    #[cfg(windows)]
    #[test]
    fn find_executable_in_matches_windows_names_case_insensitively() {
        let dir = tmpdir("exe-win-case");
        touch(&dir.join("Rust-Analyzer.EXE"));
        let found = find_executable_in("rust-analyzer", std::slice::from_ref(&dir), &["", ".exe"])
            .expect("case-insensitive match");
        let name = found.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.eq_ignore_ascii_case("rust-analyzer.exe"));
    }

    #[cfg(unix)]
    #[test]
    fn find_executable_in_is_case_sensitive_on_unix() {
        let dir = tmpdir("exe-unix-case");
        touch(&dir.join("Rust-Analyzer"));
        // macOS APFS is case-insensitive by default; there the filesystem itself matches.
        if dir.join("rust-analyzer").exists() {
            return;
        }
        assert_eq!(
            find_executable_in("rust-analyzer", std::slice::from_ref(&dir), &[""]),
            None
        );
    }
}
