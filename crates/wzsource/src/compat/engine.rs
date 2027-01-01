use crate::compat::host::Host;
use crate::compat::java::JavaVm;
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
        if let Some(dex) = self.package.primary_dex() {
            return DexEngine::new(dex, self.host)
                .with_limits(self.limits)
                .execute(class_name, name, descriptor, receiver, args);
        }
        if !self.package.class_files.is_empty() {
            let classes = self.package.parsed_java_classes()?;
            return JavaVm::with_limits(classes, self.host, self.limits)
                .execute_named(class_name, name, descriptor, receiver, args);
        }
        bail!("package contains no executable classes")
    }
}
