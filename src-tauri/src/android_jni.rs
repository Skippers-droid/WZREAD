use jni::objects::{JClass, JObject, JValue};
use jni::JavaVM;

pub(crate) fn with_storage_saver_class<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut jni::JNIEnv, &JClass, &JObject) -> Option<R>,
{
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm() as *mut _) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ctx.context() as *mut _) };

    let loader = env
        .call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .ok()?
        .l()
        .ok()?;

    let class_name = env.new_string("com.whitzscott.wzread.StorageSaver").ok()?;
    let class_obj = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&class_name)],
        )
        .ok()?
        .l()
        .ok()?;
    let class: JClass = class_obj.into();

    f(&mut env, &class, &activity)
}

pub(crate) fn external_data_dir() -> Option<std::path::PathBuf> {
    with_storage_saver_class(|env, class, activity| {
        let result = env
            .call_static_method(
                class,
                "externalDataDir",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(activity)],
            )
            .ok()?;
        let value = result.l().ok()?;
        let text: String = env.get_string(&value.into()).ok()?.into();
        if text.trim().is_empty() {
            None
        } else {
            Some(std::path::PathBuf::from(text))
        }
    })
}

pub(crate) fn save_to_downloads(filename: &str, text: &str) -> Option<String> {
    with_storage_saver_class(|env, class, activity| {
        let j_filename = env.new_string(filename).ok()?;
        let j_text = env.new_string(text).ok()?;
        let result = env
            .call_static_method(
                class,
                "saveToDownloads",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(activity),
                    JValue::Object(&j_filename),
                    JValue::Object(&j_text),
                ],
            )
            .ok()?;
        let value = result.l().ok()?;
        let out: String = env.get_string(&value.into()).ok()?.into();
        Some(out)
    })
}
