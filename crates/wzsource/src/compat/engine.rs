use crate::compat::host::Host;
use crate::compat::java::JavaVm;
use crate::compat::layer::{compat_layer, CompatLayer};
use crate::compat::package::Package;
use crate::compat::value::Value;
use crate::compat::vm::{DexEngine, VmLimits};
use anyhow::{bail, Result};
use std::path::Path;

pub struct CompatEngine<'a> {
    package: Package,
    host: &'a dyn Host,
    limits: VmLimits,
}

impl<'a> CompatEngine<'a> {
    pub fn new(package: Package, host: &'a dyn Host) -> Self {
        Self {
            package,
            host,
            limits: VmLimits::default(),
        }
    }

    pub fn load(path: &Path, host: &'a dyn Host) -> Result<Self> {
        Ok(Self::new(Package::load(path)?, host))
    }

    pub fn from_bytes(name: impl Into<String>, bytes: &[u8], host: &'a dyn Host) -> Result<Self> {
        Ok(Self::new(Package::from_bytes(name, bytes)?, host))
    }

    pub fn with_limits(mut self, limits: VmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn package(&self) -> &Package {
        &self.package
    }

    pub fn execute(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        execute_package(
            &self.package,
            self.host,
            self.limits,
            class_name,
            name,
            descriptor,
            receiver,
            args,
        )
    }
}

pub fn execute_package(
    package: &Package,
    host: &dyn Host,
    limits: VmLimits,
    class_name: &str,
    name: &str,
    descriptor: Option<&str>,
    receiver: Option<Value>,
    args: Vec<Value>,
) -> Result<Value> {
    let layer = compat_layer();
    let use_java = match layer {
        CompatLayer::Java => true,
        CompatLayer::Apk => false,
        CompatLayer::Auto => package.dex_files.is_empty(),
    };

    if use_java {
        if package.class_files.is_empty() {
            bail!("Java compatibility layer selected but the package contains no Java classes");
        }
        let classes = package.parsed_java_classes()?;
        return JavaVm::with_limits(classes, host, limits)
            .execute_named(class_name, name, descriptor, receiver, args);
    }

    if let Some(dex) = package.dex_for_class(class_name) {
        return DexEngine::new(dex, host)
            .with_limits(limits)
            .execute(class_name, name, descriptor, receiver, args);
    }

    // A class may be supplied by a Java archive even when the APK also has DEX.
    // Auto mode can fall back to it; an explicit APK selection reports the mismatch.
    if !package.class_files.is_empty() && layer == CompatLayer::Auto {
        let classes = package.parsed_java_classes()?;
        return JavaVm::with_limits(classes, host, limits)
            .execute_named(class_name, name, descriptor, receiver, args);
    }
    if package.dex_files.is_empty() && layer == CompatLayer::Apk {
        bail!("APK compatibility layer selected but the package contains no DEX files");
    }
    if let Some(dex) = package.primary_dex() {
        return DexEngine::new(dex, host)
            .with_limits(limits)
            .execute(class_name, name, descriptor, receiver, args);
    }
    bail!("package contains no executable classes for the selected compatibility layer")
}
