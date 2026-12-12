//! Android 导出桥：SAF `ACTION_CREATE_DOCUMENT` + 分块 OutputStream。
//!
//! XARC 是顺序格式，不需要 seek，所以可以直接写 SAF 的不可回写流；
//! 桌面端不用这个文件，直接 `std::fs::File`。
//!
//! 类引用在 `JniWriter::new` 时解析一次并存成 `GlobalRef`：每块数据都要
//! `loadClass` 一次太浪费，而 `FindClass` 在 native 线程上根本找不到应用类。

use std::io::{self, Write};

use jni::objects::{JClass, JValue};
use jni::JavaVM;

use crate::android_jni::{call_static, find_app_class, take_string, vm, with_env};

const CLASS: &str = "com.xarchive.app.ExportBridge";

fn jio(msg: impl std::fmt::Display) -> io::Error {
    io::Error::other(msg.to_string())
}

/// 打开系统"创建文档"选择器；结果异步到达，由 `take_picked()` 在后续帧取。
pub fn pick(json: bool) -> Result<(), String> {
    with_env(|env| {
        let cls = find_app_class(env, CLASS)?;
        call_static(env, &cls, "pick", "(Z)V", &[JValue::Bool(json as u8)])?;
        Ok(())
    })
}

pub fn take_picked() -> Option<String> {
    with_env(|env| {
        let cls = find_app_class(env, CLASS)?;
        let v = call_static(env, &cls, "takePicked", "()Ljava/lang/String;", &[])?;
        take_string(env, v)
    })
    .ok()
    .flatten()
}

/// 实现 `Write`，把 Rust 的每个分块送给 Kotlin 的 OutputStream。
pub struct JniWriter {
    vm: JavaVM,
    /// `ExportBridge` 的全局引用；每次写的时候转成 local ref 再调用
    class: jni::objects::GlobalRef,
}

impl JniWriter {
    pub fn new() -> io::Result<Self> {
        let vm = vm().map_err(jio)?;
        let (class, _) = {
            let mut env = vm
                .attach_current_thread()
                .map_err(|e| jio(format!("JNI attach 失败：{e}")))?;
            let _ = env.exception_clear();
            let cls = find_app_class(&mut env, CLASS).map_err(jio)?;
            let global = env.new_global_ref(&cls).map_err(|e| jio(format!("类引用失败：{e}")))?;
            let opened = call_static(&mut env, &cls, "begin", "()Z", &[])
                .map_err(|e| jio(format!("打开输出流失败：{e}")))?
                .z()
                .map_err(|e| jio(format!("begin 返回值异常：{e}")))?;
            if !opened {
                return Err(jio("系统没有给出可写的文件，请重新选一次保存位置"));
            }
            (global, ())
        };
        Ok(Self { vm, class })
    }

    fn call_write(&mut self, data: &[u8]) -> io::Result<()> {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|e| jio(format!("JNI attach 失败：{e}")))?;
        let local = env
            .new_local_ref(&self.class)
            .map_err(|e| jio(format!("类引用失败：{e}")))?;
        let cls = JClass::from(local);
        let arr = env
            .byte_array_from_slice(data)
            .map_err(|e| jio(format!("JNI 分配数组失败：{e}")))?;
        call_static(&mut env, &cls, "write", "([B)V", &[JValue::Object(&arr)]).map_err(jio)?;
        Ok(())
    }

    fn call_void(&mut self, method: &str) {
        if let Ok(mut env) = self.vm.attach_current_thread() {
            if let Ok(local) = env.new_local_ref(&self.class) {
                let cls = JClass::from(local);
                let _ = call_static(&mut env, &cls, method, "()V", &[]);
            }
        }
    }
}

impl Write for JniWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.call_write(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.call_void("flush");
        Ok(())
    }
}

impl Drop for JniWriter {
    fn drop(&mut self) {
        self.call_void("close");
    }
}
