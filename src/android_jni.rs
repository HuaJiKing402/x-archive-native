//! Android JNI 小工具：找类、调静态方法、把 Java 异常翻成人话。
//!
//! 播放、导入、导出三处 JNI 都踩过同一组坑，所以收在这里：
//!
//! 1. **不能靠 `FindClass` 找应用类。** 从 native 线程发起时用的是「启动类加载器」的
//!    上下文，`com.xarchive.app.*` 不在它的搜索范围里，必须走
//!    `Activity.getClassLoader().loadClass(...)`。
//! 2. **失败后必须清挂起异常。** 一个没清的 pending exception 会让同一线程之后
//!    每一次 `new_string` / `call_method` 都失败，报错还只有一句
//!    「Java exception was thrown」——不看异常本身根本查不下去。
//! 3. **不要吞错误。** 以前这里是 `let _ = env.call_static_method(...)`，
//!    调用失败时界面上什么都不发生，用户只能看到「点了没反应」。

use jni::objects::{JClass, JObject, JString, JValue, JValueOwned};
use jni::{JNIEnv, JavaVM};

/// 取 JavaVM。`ndk_context` 在 NativeActivity 启动时填好。
pub fn vm() -> Result<JavaVM, String> {
    let raw = ndk_context::android_context().vm();
    unsafe { JavaVM::from_raw(raw.cast()) }.map_err(|e| format!("取不到 JavaVM：{e}"))
}

/// 在 attached 的 env 上跑一段 JNI，进场顺手清一次可能残留的挂起异常。
pub fn with_env<T>(f: impl FnOnce(&mut JNIEnv) -> Result<T, String>) -> Result<T, String> {
    let vm = vm()?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("JNI attach 失败：{e}"))?;
    let _ = env.exception_clear();
    f(&mut env)
}

/// 按名字加载应用自己的类（`com.xarchive.app.Xxx`，点号分隔）。
pub fn find_app_class<'l>(env: &mut JNIEnv<'l>, name: &str) -> Result<JClass<'l>, String> {
    let ctx = ndk_context::android_context();
    // 这是 Kotlin 侧的全局引用，生命周期由 Java 管，不需要 local ref 清理
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    let loader = env
        .call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .map_err(|e| format!("取 ClassLoader 失败：{e}"))?
        .l()
        .map_err(|e| format!("取 ClassLoader 失败：{e}"))?;
    let jname = env
        .new_string(name)
        .map_err(|e| format!("类名转 JNI 字符串失败：{e}"))?;
    let class = env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&jname)],
    );
    if let Some(desc) = exception_text(env) {
        return Err(format!("加载 {name} 失败：{desc}"));
    }
    let class = class
        .map_err(|e| format!("加载 {name} 失败：{e}"))?
        .l()
        .map_err(|e| format!("加载 {name} 失败：{e}"))?;
    Ok(JClass::from(class))
}

/// 调静态方法，异常转成可读文本（而不是让 `Java exception was thrown` 糊过去）。
pub fn call_static<'l, 'a>(
    env: &mut JNIEnv<'l>,
    class: &JClass<'l>,
    method: &str,
    sig: &str,
    args: &[JValue<'l, 'a>],
) -> Result<JValueOwned<'l>, String> {
    let res = env.call_static_method(class, method, sig, args);
    if let Some(desc) = exception_text(env) {
        return Err(desc);
    }
    res.map_err(|e| format!("调用 {method} 失败：{e}"))
}

/// 读 `String?` 返回值：null 或空串都当 `None`。
pub fn take_string(env: &mut JNIEnv, value: JValueOwned) -> Result<Option<String>, String> {
    let obj = value.l().map_err(|e| format!("返回值类型不对：{e}"))?;
    if obj.is_null() {
        return Ok(None);
    }
    let s = JString::from(obj);
    let text = env
        .get_string(&s)
        .map_err(|e| format!("读字符串失败：{e}"))?
        .to_string_lossy()
        .into_owned();
    Ok((!text.is_empty()).then_some(text))
}

/// 把当前挂起的 Java 异常读成 `toString()` 文本，读完即清。
pub fn exception_text(env: &mut JNIEnv) -> Option<String> {
    if !env.exception_check().ok()? {
        return None;
    }
    let t = env.exception_occurred().ok()?;
    let obj = env
        .call_method(&t, "toString", "()Ljava/lang/String;", &[])
        .ok()
        .and_then(|v| v.l().ok())
        .filter(|o| !o.is_null());
    let text = obj.and_then(|o| {
        let s = JString::from(o);
        env.get_string(&s)
            .ok()
            .map(|x| x.to_string_lossy().into_owned())
    });
    // 读异常本身也会留下挂起异常，必须清掉再继续
    let _ = env.exception_clear();
    text
}
