use crate::compat::dex::DexFile;
use crate::compat::java::JavaClass;
use anyhow::{bail, Context, Result};
use once_cell::sync::OnceCell;
use std::io::{Cursor, Read};
use std::path::Path;

const MAX_PACKAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_DEX_BYTES: usize = 32 * 1024 * 1024;
const MAX_CLASS_BYTES: usize = 16 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 4096;
const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    Apk,
    Jar,
    Dex,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub kind: PackageKind,
    pub name: String,
    pub dex_files: Vec<DexFile>,
    pub class_files: Vec<Vec<u8>>,
    java_classes: OnceCell<Vec<JavaClass>>,
}

impl Package {
    pub fn from_dex_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        let dex = DexFile::parse(bytes).context("failed to parse DEX package")?;
        Ok(Self {
            kind: PackageKind::Dex,
            name: name.into(),
            dex_files: vec![dex],
            class_files: Vec::new(),
            java_classes: OnceCell::new(),
        })
    }

    pub fn from_apk_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        Self::from_archive(name.into(), bytes, PackageKind::Apk)
    }

    pub fn from_jar_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        Self::from_archive(name.into(), bytes, PackageKind::Jar)
    }

    pub fn from_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        let name = name.into();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".apk") {
            Self::from_apk_bytes(name, bytes)
        } else if lower.ends_with(".jar") {
            Self::from_jar_bytes(name, bytes)
        } else if lower.ends_with(".dex") || bytes.starts_with(b"dex\n") {
            Self::from_dex_bytes(name, bytes)
        } else {
            Self::from_archive(name, bytes, PackageKind::Apk)
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read package {}", path.display()))?;
        if bytes.len() > MAX_PACKAGE_BYTES {
            bail!("package {} exceeds the size limit", path.display());
        }
        Self::from_bytes(
            path.file_name().unwrap_or_default().to_string_lossy(),
            &bytes,
        )
    }

    pub fn parsed_java_classes(&self) -> Result<&[JavaClass]> {
        if self.java_classes.get().is_none() {
            let classes = self
                .class_files
                .iter()
                .map(|bytes| JavaClass::parse(bytes))
                .collect::<Result<Vec<_>>>()?;
            let _ = self.java_classes.set(classes);
        }
        self.java_classes
            .get()
            .map(Vec::as_slice)
            .context("Java classes could not be initialized")
    }

    pub fn primary_dex(&self) -> Option<&DexFile> {
        self.dex_files.first()
    }

    pub fn dex_for_class(&self, class_name: &str) -> Option<&DexFile> {
        let normalized = crate::compat::java::normalize_class_name(class_name);
        self.dex_files.iter().find(|dex| {
            dex.classes().iter().any(|class| {
                crate::compat::java::normalize_class_name(&class.class_name) == normalized
            })
        })
    }

    fn from_archive(name: String, bytes: &[u8], kind: PackageKind) -> Result<Self> {
        if bytes.len() > MAX_PACKAGE_BYTES {
            bail!("package exceeds the {} byte limit", MAX_PACKAGE_BYTES);
        }
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
            .context("package is not a readable ZIP/APK/JAR archive")?;
        if archive.len() > MAX_ARCHIVE_ENTRIES {
            bail!("package contains too many archive entries");
        }
        let mut dex_files = Vec::new();
        let mut class_files = Vec::new();
        let mut total_uncompressed = 0u64;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .with_context(|| format!("failed to open archive entry {}", index))?;
            let entry_name = entry.name().to_string();
            let lower = entry_name.to_ascii_lowercase();
            let is_dex = lower.ends_with(".dex");
            let is_class = lower.ends_with(".class");
            if !is_dex && !is_class {
                continue;
            }
            let limit = if is_dex {
                MAX_DEX_BYTES
            } else {
                MAX_CLASS_BYTES
            };
            if entry.size() > limit as u64 {
                bail!("archive entry {} exceeds the size limit", entry_name);
            }
            total_uncompressed = total_uncompressed.saturating_add(entry.size());
            if total_uncompressed > MAX_ARCHIVE_UNCOMPRESSED_BYTES {
                bail!("package exceeds the uncompressed archive size limit");
            }
            let mut content = Vec::new();
            entry
                .by_ref()
                .take(limit as u64 + 1)
                .read_to_end(&mut content)
                .with_context(|| format!("failed to read archive entry {}", entry_name))?;
            if content.len() > limit {
                bail!("archive entry {} exceeds the size limit", entry_name);
            }
            if is_dex {
                dex_files.push(
                    DexFile::parse(&content)
                        .with_context(|| format!("failed to parse {}", entry_name))?,
                );
            } else {
                class_files.push(content);
            }
        }
        if dex_files.is_empty() && class_files.is_empty() {
            bail!("package contains neither DEX nor Java class files");
        }
        Ok(Self {
            kind,
            name,
            dex_files,
            class_files,
            java_classes: OnceCell::new(),
        })
    }
}
