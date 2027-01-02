//! Small QuickJS-compatible facade backed by the pure-Rust Boa engine.
//!
//! WZREAD uses a small subset of the former QuickJS API: runtimes, contexts,
//! promises and native functions. Keeping that subset here lets Android builds
//! avoid rquickjs-sys and its bindgen/C cross-compilation requirements.
//!
//! Boa does not expose QuickJS's hard heap-limit API. The memory-limit method
//! is retained for call-site compatibility; stack limits are applied and
//! deadline handlers are checked around evaluation and job processing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use boa_engine::builtins::promise::PromiseState;
use boa_engine::object::builtins::JsPromise;
use boa_engine::property::Attribute;
use boa_engine::{
    js_string, Context as BoaContext, JsNativeError, JsResult, JsValue, NativeFunction, Source,
};

static NEXT_CONTEXT_ID: AtomicU64 = AtomicU64::new(1);

type NativeCallback = Rc<dyn Fn(&[String]) -> Result<String, String>>;

thread_local! {
    static CALLBACKS: RefCell<HashMap<String, NativeCallback>> = RefCell::new(HashMap::new());
}

struct RuntimeConfig {
    memory_limit: usize,
    stack_size: usize,
    interrupt_handler: Option<Box<dyn Fn() -> bool>>,
}

/// Runtime configuration shared with its contexts.
#[derive(Clone)]
pub struct Runtime {
    config: Rc<RefCell<RuntimeConfig>>,
}

impl Runtime {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            config: Rc::new(RefCell::new(RuntimeConfig {
                memory_limit: 64 * 1024 * 1024,
                stack_size: 1024 * 1024,
                interrupt_handler: None,
            })),
        })
    }

    pub fn set_memory_limit(&self, value: usize) {
        self.config.borrow_mut().memory_limit = value;
    }

    pub fn set_max_stack_size(&self, value: usize) {
        self.config.borrow_mut().stack_size = value;
    }

    pub fn set_interrupt_handler(&self, handler: Option<Box<dyn Fn() -> bool>>) {
        self.config.borrow_mut().interrupt_handler = handler;
    }

    fn interrupted(&self) -> bool {
        self.config
            .borrow()
            .interrupt_handler
            .as_ref()
            .map(|handler| handler())
            .unwrap_or(false)
    }
}

struct ContextInner {
    context: BoaContext,
    runtime: Runtime,
    id: u64,
}

impl Drop for ContextInner {
    fn drop(&mut self) {
        let prefix = format!("{}:", self.id);
        CALLBACKS.with(|callbacks| {
            callbacks
                .borrow_mut()
                .retain(|key, _| !key.starts_with(&prefix));
        });
    }
}

/// A context handle. Clones refer to the same JavaScript realm.
#[derive(Clone)]
pub struct Context {
    inner: Rc<RefCell<ContextInner>>,
}

impl Context {
    pub fn full(runtime: &Runtime) -> Result<Self, String> {
        let id = NEXT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed);
        let mut context = BoaContext::default();
        let id_text = id.to_string();
        context
            .register_global_property(
                js_string!("__wz_context_id"),
                js_string!(id_text.as_str()),
                Attribute::all(),
            )
            .map_err(|error| error.to_string())?;
        context
            .register_global_callable(
                js_string!("__wz_native_dispatch"),
                0,
                NativeFunction::from_fn_ptr(native_dispatch),
            )
            .map_err(|error| error.to_string())?;

        let config = runtime.config.borrow();
        let mut limits = context.runtime_limits();
        limits.set_stack_size_limit(config.stack_size);
        context.set_runtime_limits(limits);
        drop(config);

        Ok(Self {
            inner: Rc::new(RefCell::new(ContextInner {
                context,
                runtime: runtime.clone(),
                id,
            })),
        })
    }

    /// Run a closure with a handle to this context. The handle is cheap to
    /// clone, so no RefCell borrow is held across the closure.
    pub fn with<R>(&self, f: impl FnOnce(&mut Context) -> R) -> R {
        let mut context = self.clone();
        f(&mut context)
    }

    pub fn eval<T: FromJs, R: AsRef<[u8]>>(&self, source: R) -> Result<T, String> {
        self.check_interrupt()?;
        let value = {
            let mut inner = self.inner.borrow_mut();
            let value = inner
                .context
                .eval(Source::from_bytes(source.as_ref()))
                .map_err(|error| error.to_string())?;
            inner
                .context
                .run_jobs()
                .map_err(|error| error.to_string())?;
            value
        };
        self.check_interrupt()?;
        T::from_js(self, value)
    }

    pub fn globals(&self) -> Globals {
        Globals {
            context: self.clone(),
        }
    }

    fn run_jobs(&self) -> Result<(), String> {
        self.inner
            .borrow_mut()
            .context
            .run_jobs()
            .map_err(|error| error.to_string())
    }

    fn check_interrupt(&self) -> Result<(), String> {
        if self.inner.borrow().runtime.interrupted() {
            Err("JavaScript execution interrupted".to_string())
        } else {
            Ok(())
        }
    }
}

/// Conversion used by `Context::eval` and `Promise::finish`.
pub trait FromJs: Sized {
    fn from_js(context: &Context, value: JsValue) -> Result<Self, String>;
}

impl FromJs for () {
    fn from_js(_context: &Context, _value: JsValue) -> Result<Self, String> {
        Ok(())
    }
}

impl FromJs for String {
    fn from_js(context: &Context, value: JsValue) -> Result<Self, String> {
        let mut inner = context.inner.borrow_mut();
        let string = value
            .to_string(&mut inner.context)
            .map_err(|error| error.to_string())?;
        Ok(string.to_std_string_escaped())
    }
}

impl FromJs for Promise {
    fn from_js(context: &Context, value: JsValue) -> Result<Self, String> {
        let promise = value
            .as_promise()
            .ok_or_else(|| "Expected a JavaScript Promise".to_string())?;
        Ok(Self {
            context: context.clone(),
            promise,
        })
    }
}

/// A JavaScript promise that can be finished from Rust.
pub struct Promise {
    context: Context,
    promise: JsPromise,
}

impl Promise {
    pub fn finish<T: FromJs>(&self) -> Result<T, String> {
        self.context.run_jobs()?;
        match self.promise.state() {
            PromiseState::Fulfilled(value) => T::from_js(&self.context, value),
            PromiseState::Rejected(value) => {
                let mut inner = self.context.inner.borrow_mut();
                let message = value
                    .to_string(&mut inner.context)
                    .map_err(|error| error.to_string())?
                    .to_std_string_escaped();
                Err(message)
            }
            PromiseState::Pending => Err("JavaScript Promise did not settle".to_string()),
        }
    }
}

/// Global-object accessor used by the existing native-function setup code.
pub struct Globals {
    context: Context,
}

impl Globals {
    pub fn set(&self, name: &str, function: Function) -> Result<(), String> {
        register_native(&self.context, name, function.callback)
    }
}

/// A native callback awaiting registration under a global JavaScript name.
pub struct Function {
    callback: NativeCallback,
}

impl Function {
    pub fn new<F, Args>(_context: Context, callback: F) -> Result<Self, String>
    where
        F: NativeFn<Args> + 'static,
        Args: 'static,
    {
        Ok(Self {
            callback: callback.into_callback(),
        })
    }
}

fn register_native(context: &Context, name: &str, callback: NativeCallback) -> Result<(), String> {
    let id = context.inner.borrow().id;
    let key = format!("{}:{}", id, name);
    CALLBACKS.with(|callbacks| {
        callbacks.borrow_mut().insert(key, callback);
    });

    let name_json = serde_json::to_string(name).map_err(|error| error.to_string())?;
    let wrapper = format!(
        "globalThis[{name_json}] = (...args) => __wz_native_dispatch({name_json}, ...args);"
    );
    context.eval::<(), _>(wrapper.as_bytes())
}

fn context_id(context: &mut BoaContext) -> Result<String, String> {
    let global = context.global_object();
    let value = global
        .get(js_string!("__wz_context_id"), context)
        .map_err(|error| error.to_string())?;
    let id = value
        .to_string(context)
        .map_err(|error| error.to_string())?;
    Ok(id.to_std_string_escaped())
}

fn native_dispatch(
    _this: &JsValue,
    args: &[JsValue],
    context: &mut BoaContext,
) -> JsResult<JsValue> {
    let result = (|| -> Result<String, String> {
        let id = context_id(context)?;
        let operation = args
            .first()
            .ok_or_else(|| "Missing native operation".to_string())?
            .to_string(context)
            .map_err(|error| error.to_string())?
            .to_std_string_escaped();
        let callback = CALLBACKS.with(|callbacks| {
            callbacks
                .borrow()
                .get(&format!("{}:{}", id, operation))
                .cloned()
        });
        let callback = callback.ok_or_else(|| {
            format!(
                "Native function '{}' is not registered for this context",
                operation
            )
        })?;
        let mut values = Vec::with_capacity(args.len().saturating_sub(1));
        for value in args.iter().skip(1) {
            values.push(
                value
                    .to_string(context)
                    .map_err(|error| error.to_string())?
                    .to_std_string_escaped(),
            );
        }
        callback(&values)
    })();

    match result {
        Ok(value) => Ok(JsValue::from(js_string!(value.as_str()))),
        Err(message) => Err(JsNativeError::error().with_message(message).into()),
    }
}

pub trait FromNativeArg: Sized {
    fn from_native(value: &str) -> Result<Self, String>;
}

impl FromNativeArg for String {
    fn from_native(value: &str) -> Result<Self, String> {
        Ok(value.to_string())
    }
}

impl FromNativeArg for i32 {
    fn from_native(value: &str) -> Result<Self, String> {
        value
            .parse::<i32>()
            .map_err(|error| format!("Invalid integer argument: {}", error))
    }
}

pub trait IntoNativeReturn {
    fn into_native_return(self) -> String;
}

impl IntoNativeReturn for String {
    fn into_native_return(self) -> String {
        self
    }
}

impl IntoNativeReturn for () {
    fn into_native_return(self) -> String {
        String::new()
    }
}

fn native_arg<T: FromNativeArg>(args: &[String], index: usize) -> Result<T, String> {
    let value = args
        .get(index)
        .ok_or_else(|| format!("Missing native argument {}", index))?;
    T::from_native(value)
}

/// Converts the small set of typed Rust closure signatures used by WZREAD
/// into the dispatcher's string-based callback representation.
pub trait NativeFn<Args> {
    fn into_callback(self) -> NativeCallback;
}

impl<F, A, R> NativeFn<(A,)> for F
where
    F: Fn(A) -> R + 'static,
    A: FromNativeArg + 'static,
    R: IntoNativeReturn + 'static,
{
    fn into_callback(self) -> NativeCallback {
        Rc::new(move |args| {
            let a = native_arg::<A>(args, 0)?;
            Ok(self(a).into_native_return())
        })
    }
}

impl<F, A, B, R> NativeFn<(A, B)> for F
where
    F: Fn(A, B) -> R + 'static,
    A: FromNativeArg + 'static,
    B: FromNativeArg + 'static,
    R: IntoNativeReturn + 'static,
{
    fn into_callback(self) -> NativeCallback {
        Rc::new(move |args| {
            let a = native_arg::<A>(args, 0)?;
            let b = native_arg::<B>(args, 1)?;
            Ok(self(a, b).into_native_return())
        })
    }
}

impl<F, A, B, C, R> NativeFn<(A, B, C)> for F
where
    F: Fn(A, B, C) -> R + 'static,
    A: FromNativeArg + 'static,
    B: FromNativeArg + 'static,
    C: FromNativeArg + 'static,
    R: IntoNativeReturn + 'static,
{
    fn into_callback(self) -> NativeCallback {
        Rc::new(move |args| {
            let a = native_arg::<A>(args, 0)?;
            let b = native_arg::<B>(args, 1)?;
            let c = native_arg::<C>(args, 2)?;
            Ok(self(a, b, c).into_native_return())
        })
    }
}

impl<F, A, B, C, D, R> NativeFn<(A, B, C, D)> for F
where
    F: Fn(A, B, C, D) -> R + 'static,
    A: FromNativeArg + 'static,
    B: FromNativeArg + 'static,
    C: FromNativeArg + 'static,
    D: FromNativeArg + 'static,
    R: IntoNativeReturn + 'static,
{
    fn into_callback(self) -> NativeCallback {
        Rc::new(move |args| {
            let a = native_arg::<A>(args, 0)?;
            let b = native_arg::<B>(args, 1)?;
            let c = native_arg::<C>(args, 2)?;
            let d = native_arg::<D>(args, 3)?;
            Ok(self(a, b, c, d).into_native_return())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_and_finishes_promises() {
        let runtime = Runtime::new().unwrap();
        let context = Context::full(&runtime).unwrap();
        let result = context
            .with(|ctx| {
                let promise = ctx.eval::<Promise, _>(
                    b"Promise.resolve(JSON.stringify({ ok: true, value: 42 }))",
                )?;
                promise.finish::<String>()
            })
            .unwrap();
        assert_eq!(result, r#"{"ok":true,"value":42}"#);
    }

    #[test]
    fn registers_typed_native_functions() {
        let runtime = Runtime::new().unwrap();
        let context = Context::full(&runtime).unwrap();
        context
            .with(|ctx| {
                let function = Function::new(ctx.clone(), |left: String, right: String| {
                    format!("{}:{}", left, right)
                })?;
                ctx.globals().set("__test_native", function)
            })
            .unwrap();
        let result = context
            .eval::<String, _>(b"__test_native('hello', 'world')")
            .unwrap();
        assert_eq!(result, "hello:world");
    }
}
