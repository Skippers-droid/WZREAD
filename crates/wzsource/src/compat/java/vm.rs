use super::{class_descriptor, normalize_class_name, JavaClass, JavaMethodRef, ValueConstant};
use crate::compat::host::{Host, HostCall};
use crate::compat::package::Package;
use crate::compat::value::{Object, Value};
use crate::compat::vm::VmLimits;
use anyhow::{bail, Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;

pub struct JavaEngine<'a> {
    classes: Vec<JavaClass>,
    host: &'a dyn Host,
    limits: VmLimits,
}

pub struct JavaVm<'a> {
    classes: &'a [JavaClass],
    host: &'a dyn Host,
    limits: VmLimits,
    static_fields: RefCell<HashMap<String, Value>>,
}

impl<'a> JavaEngine<'a> {
    pub fn new(classes: Vec<JavaClass>, host: &'a dyn Host) -> Self {
        Self {
            classes,
            host,
            limits: VmLimits::default(),
        }
    }

    pub fn from_class_bytes(class_bytes: Vec<Vec<u8>>, host: &'a dyn Host) -> Result<Self> {
        let classes = class_bytes
            .iter()
            .map(|bytes| JavaClass::parse(bytes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::new(classes, host))
    }

    pub fn from_package(package: &Package, host: &'a dyn Host) -> Result<Self> {
        if package.class_files.is_empty() {
            bail!("package does not contain Java class files");
        }
        let classes = package
            .class_files
            .iter()
            .map(|bytes| JavaClass::parse(bytes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::new(classes, host))
    }

    pub fn with_limits(mut self, limits: VmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn classes(&self) -> &[JavaClass] {
        &self.classes
    }

    pub fn execute(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let vm = JavaVm::with_limits(&self.classes, self.host, self.limits);
        vm.execute_named(class_name, name, descriptor, receiver, args)
    }
}

impl<'a> JavaVm<'a> {
    pub fn new(classes: &'a [JavaClass], host: &'a dyn Host) -> Self {
        Self::with_limits(classes, host, VmLimits::default())
    }

    pub fn with_limits(classes: &'a [JavaClass], host: &'a dyn Host, limits: VmLimits) -> Self {
        Self {
            classes,
            host,
            limits,
            static_fields: RefCell::new(HashMap::new()),
        }
    }

    pub fn execute_named(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let normalized = normalize_class_name(class_name);
        let class_index = self
            .classes
            .iter()
            .position(|class| normalize_class_name(&class.name) == normalized)
            .ok_or_else(|| anyhow::anyhow!("Java class {} was not found", class_name))?;
        let class = &self.classes[class_index];
        let method_index = class
            .method(name, descriptor)
            .ok_or_else(|| anyhow::anyhow!("Java method {}.{} was not found", class_name, name))?;
        let mut steps = 0;
        self.execute_at(class_index, method_index, receiver, args, 0, &mut steps)
    }

    fn execute_at(
        &self,
        class_index: usize,
        method_index: usize,
        receiver: Option<Value>,
        args: Vec<Value>,
        depth: usize,
        steps: &mut usize,
    ) -> Result<Value> {
        if depth > self.limits.max_depth {
            bail!("Java call depth exceeds {}", self.limits.max_depth);
        }
        let class = &self.classes[class_index];
        let method = class.methods.get(method_index).cloned().ok_or_else(|| {
            anyhow::anyhow!("Java method index {} is out of bounds", method_index)
        })?;
        let reference = JavaMethodRef {
            class_name: class.name.clone(),
            name: method.name.clone(),
            descriptor: method.descriptor.clone(),
        };
        if method.code.is_none() || is_host_class(&class.name) {
            return self.invoke_host(&reference, receiver, args, method.is_static());
        }
        self.run_code(class_index, method_index, receiver, args, depth, steps)
    }

    fn invoke_host(
        &self,
        reference: &JavaMethodRef,
        receiver: Option<Value>,
        args: Vec<Value>,
        is_static: bool,
    ) -> Result<Value> {
        self.host
            .invoke(HostCall {
                class_name: class_descriptor(&reference.class_name),
                name: reference.name.clone(),
                descriptor: reference.descriptor.clone(),
                receiver: if is_static { None } else { receiver },
                args,
            })
            .with_context(|| {
                format!(
                    "Java host invocation failed for {}.{}",
                    reference.class_name, reference.name
                )
            })
    }

    fn resolve_method(&self, reference: &JavaMethodRef) -> Option<(usize, usize)> {
        let mut class_index = self.classes.iter().position(|class| {
            normalize_class_name(&class.name) == normalize_class_name(&reference.class_name)
        })?;
        let mut remaining = self.classes.len().saturating_add(1);
        while remaining > 0 {
            remaining -= 1;
            let class = &self.classes[class_index];
            if let Some(method_index) = class.method(&reference.name, Some(&reference.descriptor)) {
                return Some((class_index, method_index));
            }
            let Some(super_name) = class.super_name.as_deref() else {
                break;
            };
            class_index = self.classes.iter().position(|class| {
                normalize_class_name(&class.name) == normalize_class_name(super_name)
            })?;
        }
        None
    }

}

mod execute;
mod helpers;

use helpers::*;
