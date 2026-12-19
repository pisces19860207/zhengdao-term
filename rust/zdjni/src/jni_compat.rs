// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 第一方最小 JNI 绑定（P5 第 26 项）。
//!
//! 只覆盖 `zdjni` 真正用到的 JNI 调用面，直接按 NDK r27 `jni.h` 的
//! `JNINativeInterface` / `JNIInvokeInterface` 稳定 ABI 访问函数表；
//! 函数表槽位序号逐一对照 NDK `jni.h`（233 项 + 8 项），不依赖 `jni` crate。
//!
//! 与 `rustls-platform-verifier` 的关系：后者仅在 `rust/core` 内使用自己的
//! `jni 0.21` 与 Java 交互（Android 平台证书库），属于传递依赖；`zdjni`
//! 自身不再直接依赖 `jni` crate。两套 FFI 各自按 JNI 稳定 ABI 调用，互不传递类型。

#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::ptr;
use std::sync::Arc;

pub mod sys {
    use std::ffi::c_void;

    pub type jboolean = u8;
    pub type jbyte = i8;
    pub type jchar = u16;
    pub type jshort = i16;
    pub type jint = i32;
    pub type jlong = i64;
    pub type jfloat = f32;
    pub type jdouble = f64;
    pub type jsize = jint;
    pub type jobject = *mut c_void;
    pub type jclass = jobject;
    pub type jstring = jobject;
    pub type jthrowable = jobject;
    pub type jbyteArray = jobject;
    pub type jintArray = jobject;
    pub type jlongArray = jobject;
    pub type jobjectArray = jobject;
    pub type jmethodID = *mut c_void;
    pub type jfieldID = *mut c_void;

    pub const JNI_FALSE: jboolean = 0;
    pub const JNI_TRUE: jboolean = 1;
    pub const JNI_OK: jint = 0;
    pub const JNI_VERSION_1_6: jint = 0x0001_0006;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union jvalue {
        pub z: jboolean,
        pub b: jbyte,
        pub c: jchar,
        pub s: jshort,
        pub i: jint,
        pub j: jlong,
        pub f: jfloat,
        pub d: jdouble,
        pub l: jobject,
    }
}

pub mod errors {
    use std::fmt;

    #[derive(Debug, Clone)]
    pub enum Error {
        Java(i32),
        Null,
        Invalid(String),
    }

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Error::Java(code) => write!(f, "JNI 调用失败（code={code}）"),
                Error::Null => write!(f, "JNI 引用为空"),
                Error::Invalid(msg) => write!(f, "{msg}"),
            }
        }
    }

    impl std::error::Error for Error {}

    pub type Result<T> = std::result::Result<T, Error>;
}

pub mod objects {
    use super::errors::{Error, Result};
    use super::sys::*;
    use std::ffi::c_void;
    use std::ops::Deref;

    pub trait JObjectRef {
        fn raw(&self) -> jobject;
    }

    #[derive(Clone, Copy)]
    #[repr(transparent)]
    pub struct JObject {
        pub(crate) raw: jobject,
    }

    impl JObject {
        pub fn null() -> Self {
            Self { raw: std::ptr::null_mut() }
        }
        pub fn is_null(&self) -> bool {
            self.raw.is_null()
        }
        pub fn as_raw(&self) -> jobject {
            self.raw
        }
    }

    impl Default for JObject {
        fn default() -> Self {
            Self::null()
        }
    }

    impl JObjectRef for JObject {
        fn raw(&self) -> jobject {
            self.raw
        }
    }

    macro_rules! object_wrapper {
        ($name:ident) => {
            #[derive(Clone, Copy)]
            #[repr(transparent)]
            pub struct $name {
                obj: JObject,
            }
            impl $name {
                pub fn is_null(&self) -> bool {
                    self.obj.is_null()
                }
                pub fn as_raw(&self) -> jobject {
                    self.obj.as_raw()
                }
                pub fn as_obj(&self) -> &JObject {
                    &self.obj
                }
                pub fn into_raw(self) -> jobject {
                    self.obj.as_raw()
                }
                pub fn from_raw(raw: jobject) -> Self {
                    Self { obj: JObject { raw } }
                }
            }
            impl From<JObject> for $name {
                fn from(obj: JObject) -> Self {
                    Self { obj }
                }
            }
            impl From<$name> for JObject {
                fn from(v: $name) -> Self {
                    v.obj
                }
            }
            impl Deref for $name {
                type Target = JObject;
                fn deref(&self) -> &JObject {
                    &self.obj
                }
            }
            impl JObjectRef for $name {
                fn raw(&self) -> jobject {
                    self.obj.as_raw()
                }
            }
        };
    }

    object_wrapper!(JClass);
    object_wrapper!(JString);
    object_wrapper!(JByteArray);
    object_wrapper!(JIntArray);
    object_wrapper!(JLongArray);
    object_wrapper!(JObjectArray);

    pub struct JavaStr(pub String);
    impl From<JavaStr> for String {
        fn from(v: JavaStr) -> String {
            v.0
        }
    }
    impl Deref for JavaStr {
        type Target = str;
        fn deref(&self) -> &str {
            &self.0
        }
    }

    pub struct GlobalRef {
        inner: std::sync::Arc<GlobalRefInner>,
    }
    struct GlobalRefInner {
        obj: JObject,
        vm: super::JavaVM,
    }
    // SAFETY: GlobalRef 是 JVM 全局引用，本身线程安全；raw jobject 只通过 JNI 函数表访问。
    unsafe impl Send for GlobalRefInner {}
    // SAFETY: 同上，JVM 保证全局引用可跨线程使用。
    unsafe impl Sync for GlobalRefInner {}

    impl Clone for GlobalRef {
        fn clone(&self) -> Self {
            Self { inner: self.inner.clone() }
        }
    }
    impl GlobalRef {
        pub(crate) fn new(obj: JObject, vm: super::JavaVM) -> Self {
            Self { inner: std::sync::Arc::new(GlobalRefInner { obj, vm }) }
        }
        pub fn as_obj(&self) -> &JObject {
            &self.inner.obj
        }
        pub fn as_raw(&self) -> jobject {
            self.inner.obj.as_raw()
        }
        pub fn is_null(&self) -> bool {
            self.inner.obj.is_null()
        }
    }
    impl Deref for GlobalRef {
        type Target = JObject;
        fn deref(&self) -> &JObject {
            &self.inner.obj
        }
    }
    impl JObjectRef for GlobalRef {
        fn raw(&self) -> jobject {
            self.inner.obj.as_raw()
        }
    }
    impl Drop for GlobalRefInner {
        fn drop(&mut self) {
            let raw = self.obj.as_raw();
            if raw.is_null() {
                return;
            }
            if let Ok(env) = self.vm.get_env() {
                env.delete_global_ref_raw(raw);
            } else if let Ok(guard) = self.vm.attach_current_thread() {
                guard.delete_global_ref_raw(raw);
            }
        }
    }

    pub enum JValue<'a> {
        Object(&'a JObject),
        Long(jlong),
        Int(jint),
        Bool(jboolean),
        Void,
    }

    pub struct JValueOwned {
        raw: jvalue,
    }

    impl JValueOwned {
        pub(crate) fn from_raw(raw: jvalue) -> Self {
            Self { raw }
        }
        pub fn l(&self) -> Result<JObject> {
            // SAFETY: JNI 返回的对象类型结果由调用方按签名读取；我们统一从 union 读指针槽。
            Ok(JObject { raw: unsafe { self.raw.l } })
        }
        pub fn i(&self) -> Result<jint> {
            // SAFETY: 同上，按签名从 union 读 int 槽。
            Ok(unsafe { self.raw.i })
        }
        pub fn j(&self) -> Result<jlong> {
            // SAFETY: 同上，按签名从 union 读 long 槽。
            Ok(unsafe { self.raw.j })
        }
        pub fn z(&self) -> Result<jboolean> {
            // SAFETY: 同上，按签名从 union 读 boolean 槽。
            Ok(unsafe { self.raw.z })
        }
    }

    pub(crate) fn raw_of<T: JObjectRef>(o: &T) -> jobject {
        o.raw()
    }

    pub(crate) fn jvalue_of(v: &JValue) -> jvalue {
        match v {
            JValue::Object(o) => jvalue { l: o.as_raw() },
            JValue::Long(n) => jvalue { j: *n },
            JValue::Int(n) => jvalue { i: *n },
            JValue::Bool(b) => jvalue { z: *b },
            JValue::Void => jvalue { j: 0 },
        }
    }

    #[allow(dead_code)]
    pub(crate) fn null_obj() -> JObject {
        JObject { raw: std::ptr::null_mut() as jobject }
    }

    #[allow(dead_code)]
    pub(crate) fn _unused(_: *mut c_void, _: Error) {}
}

pub use objects::*;
pub use sys::*;

use errors::{Error, Result};
use objects::JObjectRef;

// JNI 函数表槽位（对照 NDK r27 jni.h；共 233 项，见模块头注释）。
const SLOT_FIND_CLASS: usize = 6;
const SLOT_THROW_NEW: usize = 14;
const SLOT_EXCEPTION_CLEAR: usize = 17;
const SLOT_NEW_GLOBAL_REF: usize = 21;
const SLOT_DELETE_GLOBAL_REF: usize = 22;
const SLOT_GET_METHOD_ID: usize = 33;
const SLOT_CALL_OBJECT_METHOD_A: usize = 36;
const SLOT_CALL_BOOLEAN_METHOD_A: usize = 39;
const SLOT_CALL_INT_METHOD_A: usize = 51;
const SLOT_CALL_LONG_METHOD_A: usize = 54;
const SLOT_CALL_VOID_METHOD_A: usize = 63;
const SLOT_GET_STATIC_METHOD_ID: usize = 113;
const SLOT_CALL_STATIC_OBJECT_METHOD_A: usize = 116;
const SLOT_CALL_STATIC_BOOLEAN_METHOD_A: usize = 119;
const SLOT_CALL_STATIC_INT_METHOD_A: usize = 131;
const SLOT_CALL_STATIC_LONG_METHOD_A: usize = 134;
const SLOT_CALL_STATIC_VOID_METHOD_A: usize = 143;
const SLOT_NEW_STRING: usize = 163;
const SLOT_GET_STRING_LENGTH: usize = 164;
const SLOT_GET_STRING_CHARS: usize = 165;
const SLOT_RELEASE_STRING_CHARS: usize = 166;
const SLOT_GET_ARRAY_LENGTH: usize = 171;
const SLOT_GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const SLOT_NEW_BYTE_ARRAY: usize = 176;
const SLOT_NEW_INT_ARRAY: usize = 179;
const SLOT_NEW_LONG_ARRAY: usize = 180;
const SLOT_GET_BYTE_ARRAY_REGION: usize = 200;
const SLOT_GET_INT_ARRAY_REGION: usize = 203;
const SLOT_GET_LONG_ARRAY_REGION: usize = 204;
const SLOT_SET_BYTE_ARRAY_REGION: usize = 208;
const SLOT_SET_INT_ARRAY_REGION: usize = 211;
const SLOT_SET_LONG_ARRAY_REGION: usize = 212;
const SLOT_GET_JAVA_VM: usize = 219;
const SLOT_EXCEPTION_CHECK: usize = 228;

const VM_SLOT_ATTACH_CURRENT_THREAD: usize = 4;
const VM_SLOT_DETACH_CURRENT_THREAD: usize = 5;
const VM_SLOT_GET_ENV: usize = 6;

const SLOT_GET_OBJECT_CLASS: usize = 31;

#[repr(transparent)]
pub struct JNIEnv<'local> {
    /// JNIEnv*：指向 JVM 提供的 `JNINativeInterface**`。
    env_ptr: *const *const c_void,
    _marker: PhantomData<&'local ()>,
}

// SAFETY: JNIEnv 仅在当前 JVM 附着线程内使用；传引用跨线程由调用方保证。
unsafe impl Send for JNIEnv<'_> {}
impl<'local> Clone for JNIEnv<'local> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'local> Copy for JNIEnv<'local> {}

impl<'local> JNIEnv<'local> {
    fn raw_env(&self) -> *mut c_void {
        self.env_ptr as *mut c_void
    }

    pub fn raw_env_ptr(&self) -> *mut c_void {
        self.env_ptr as *mut c_void
    }

    /// 复制当前 JNIEnv 句柄（jni crate 的兼容方法；句柄本身不含所有权）。
    /// SAFETY: 调用方保证在 JVM 当前附着线程内使用返回的句柄，且不跨越线程边界。
    pub unsafe fn unsafe_clone(&self) -> Self {
        *self
    }

    fn slot(&self, idx: usize) -> *const c_void {
        if self.env_ptr.is_null() {
            return ptr::null();
        }
        // SAFETY: env_ptr 指向 JVM 提供的 JNINativeInterface* 槽；idx 是对照 NDK jni.h 的固定槽位。
        let table = unsafe { *self.env_ptr };
        unsafe { *table.cast::<*const c_void>().add(idx) }
    }

    fn fn_ptr<F: Copy>(&self, idx: usize) -> Option<F> {
        let p = self.slot(idx);
        if p.is_null() {
            None
        } else {
            // SAFETY: 槽位内是 JNI 规范定义的函数指针，签名与调用处一一对应。
            Some(unsafe { std::mem::transmute_copy(&p) })
        }
    }

    pub fn get_string<T: JObjectRef>(&self, s: &T) -> Result<JavaStr> {
        let raw = objects::raw_of(s);
        if raw.is_null() {
            return Err(Error::Null);
        }
        let len_f: extern "system" fn(*mut c_void, jstring) -> jsize =
            self.fn_ptr(SLOT_GET_STRING_LENGTH).ok_or(Error::Null)?;
        let chars_f: extern "system" fn(*mut c_void, jstring, *mut jboolean) -> *const u16 =
            self.fn_ptr(SLOT_GET_STRING_CHARS).ok_or(Error::Null)?;
        let rel_f: extern "system" fn(*mut c_void, jstring, *const u16) =
            self.fn_ptr(SLOT_RELEASE_STRING_CHARS).ok_or(Error::Null)?;
        let len = len_f(self.raw_env(), raw);
        if len <= 0 {
            return Ok(JavaStr(String::new()));
        }
        let chars = chars_f(self.raw_env(), raw, ptr::null_mut());
        if chars.is_null() {
            return Err(Error::Null);
        }
        // SAFETY: JVM 保证返回 len 个 UTF-16 code units 且在本调用期间有效。
        let slice = unsafe { std::slice::from_raw_parts(chars, len as usize) };
        let out = String::from_utf16_lossy(slice);
        rel_f(self.raw_env(), raw, chars);
        Ok(JavaStr(out))
    }

    pub fn new_string<S: AsRef<str>>(&self, s: S) -> Result<JString> {
        let units: Vec<u16> = s.as_ref().encode_utf16().collect();
        let f: extern "system" fn(*mut c_void, *const u16, jsize) -> jstring =
            self.fn_ptr(SLOT_NEW_STRING).ok_or(Error::Null)?;
        let raw = f(self.raw_env(), units.as_ptr(), units.len() as jsize);
        if raw.is_null() {
            Err(Error::Null)
        } else {
            Ok(JString::from_raw(raw))
        }
    }

    pub fn get_array_length<T: JObjectRef>(&self, arr: &T) -> Result<jsize> {
        let raw = objects::raw_of(arr);
        if raw.is_null() {
            return Err(Error::Null);
        }
        let f: extern "system" fn(*mut c_void, jobject) -> jsize =
            self.fn_ptr(SLOT_GET_ARRAY_LENGTH).ok_or(Error::Null)?;
        Ok(f(self.raw_env(), raw))
    }

    pub fn get_object_array_element(&self, arr: &JObjectArray, idx: jsize) -> Result<JObject> {
        let raw = arr.as_raw();
        if raw.is_null() {
            return Err(Error::Null);
        }
        let f: extern "system" fn(*mut c_void, jobjectArray, jsize) -> jobject =
            self.fn_ptr(SLOT_GET_OBJECT_ARRAY_ELEMENT).ok_or(Error::Null)?;
        let out = f(self.raw_env(), raw, idx);
        Ok(JObject { raw: out })
    }

    pub fn convert_byte_array(&self, arr: &JByteArray) -> Result<Vec<u8>> {
        let len = self.get_array_length(arr)?;
        if len < 0 {
            return Err(Error::Java(len));
        }
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0i8; len as usize];
        self.get_byte_array_region(arr, 0, &mut buf)?;
        Ok(buf.into_iter().map(|b| b as u8).collect())
    }

    pub fn byte_array_from_slice(&self, data: &[u8]) -> Result<JByteArray> {
        let f: extern "system" fn(*mut c_void, jsize) -> jbyteArray =
            self.fn_ptr(SLOT_NEW_BYTE_ARRAY).ok_or(Error::Null)?;
        let raw = f(self.raw_env(), data.len() as jsize);
        if raw.is_null() {
            return Err(Error::Null);
        }
        let arr = JByteArray::from_raw(raw);
        let signed: Vec<i8> = data.iter().map(|b| *b as i8).collect();
        self.set_byte_array_region(&arr, 0, &signed)?;
        Ok(arr)
    }

    pub fn get_byte_array_region(
        &self,
        arr: &JByteArray,
        start: jsize,
        buf: &mut [i8],
    ) -> Result<()> {
        let f: extern "system" fn(*mut c_void, jbyteArray, jsize, jsize, *mut jbyte) =
            self.fn_ptr(SLOT_GET_BYTE_ARRAY_REGION).ok_or(Error::Null)?;
        f(self.raw_env(), arr.as_raw(), start, buf.len() as jsize, buf.as_mut_ptr());
        Ok(())
    }

    pub fn set_byte_array_region(
        &self,
        arr: &JByteArray,
        start: jsize,
        buf: &[i8],
    ) -> Result<()> {
        let f: extern "system" fn(*mut c_void, jbyteArray, jsize, jsize, *const jbyte) =
            self.fn_ptr(SLOT_SET_BYTE_ARRAY_REGION).ok_or(Error::Null)?;
        f(self.raw_env(), arr.as_raw(), start, buf.len() as jsize, buf.as_ptr());
        Ok(())
    }

    pub fn get_int_array_region(
        &self,
        arr: &JIntArray,
        start: jsize,
        buf: &mut [jint],
    ) -> Result<()> {
        let f: extern "system" fn(*mut c_void, jintArray, jsize, jsize, *mut jint) =
            self.fn_ptr(SLOT_GET_INT_ARRAY_REGION).ok_or(Error::Null)?;
        f(self.raw_env(), arr.as_raw(), start, buf.len() as jsize, buf.as_mut_ptr());
        Ok(())
    }

    pub fn set_int_array_region(
        &self,
        arr: &JIntArray,
        start: jsize,
        buf: &[jint],
    ) -> Result<()> {
        let f: extern "system" fn(*mut c_void, jintArray, jsize, jsize, *const jint) =
            self.fn_ptr(SLOT_SET_INT_ARRAY_REGION).ok_or(Error::Null)?;
        f(self.raw_env(), arr.as_raw(), start, buf.len() as jsize, buf.as_ptr());
        Ok(())
    }

    pub fn new_long_array(&self, len: jsize) -> Result<JLongArray> {
        let f: extern "system" fn(*mut c_void, jsize) -> jlongArray =
            self.fn_ptr(SLOT_NEW_LONG_ARRAY).ok_or(Error::Null)?;
        let raw = f(self.raw_env(), len);
        if raw.is_null() {
            Err(Error::Null)
        } else {
            Ok(JLongArray::from_raw(raw))
        }
    }

    pub fn set_long_array_region(
        &self,
        arr: &JLongArray,
        start: jsize,
        buf: &[jlong],
    ) -> Result<()> {
        let f: extern "system" fn(*mut c_void, jlongArray, jsize, jsize, *const jlong) =
            self.fn_ptr(SLOT_SET_LONG_ARRAY_REGION).ok_or(Error::Null)?;
        f(self.raw_env(), arr.as_raw(), start, buf.len() as jsize, buf.as_ptr());
        Ok(())
    }

    pub fn exception_check(&self) -> Result<bool> {
        let f: extern "system" fn(*mut c_void) -> jboolean =
            self.fn_ptr(SLOT_EXCEPTION_CHECK).ok_or(Error::Null)?;
        Ok(f(self.raw_env()) != 0)
    }

    pub fn exception_clear(&self) -> Result<()> {
        let f: extern "system" fn(*mut c_void) =
            self.fn_ptr(SLOT_EXCEPTION_CLEAR).ok_or(Error::Null)?;
        f(self.raw_env());
        Ok(())
    }

    pub fn throw_new<S: AsRef<str>>(&self, class: &str, msg: S) -> Result<()> {
        let find: extern "system" fn(*mut c_void, *const c_char) -> jclass =
            self.fn_ptr(SLOT_FIND_CLASS).ok_or(Error::Null)?;
        let throw: extern "system" fn(*mut c_void, jclass, *const c_char) -> jint =
            self.fn_ptr(SLOT_THROW_NEW).ok_or(Error::Null)?;
        let c = std::ffi::CString::new(class).map_err(|e| Error::Invalid(e.to_string()))?;
        let cls = find(self.raw_env(), c.as_ptr());
        if cls.is_null() {
            return Err(Error::Null);
        }
        let m = std::ffi::CString::new(msg.as_ref()).map_err(|e| Error::Invalid(e.to_string()))?;
        let rc = throw(self.raw_env(), cls, m.as_ptr());
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::Java(rc))
        }
    }

    pub fn find_class(&self, name: &str) -> Result<JClass> {
        let f: extern "system" fn(*mut c_void, *const c_char) -> jclass =
            self.fn_ptr(SLOT_FIND_CLASS).ok_or(Error::Null)?;
        let c = std::ffi::CString::new(name).map_err(|e| Error::Invalid(e.to_string()))?;
        let raw = f(self.raw_env(), c.as_ptr());
        if raw.is_null() {
            Err(Error::Null)
        } else {
            Ok(JClass::from_raw(raw))
        }
    }

    pub fn new_global_ref<T: JObjectRef>(&self, obj: &T) -> Result<GlobalRef> {
        let raw = objects::raw_of(obj);
        if raw.is_null() {
            return Ok(GlobalRef::new(JObject::null(), self.get_java_vm()?));
        }
        let f: extern "system" fn(*mut c_void, jobject) -> jobject =
            self.fn_ptr(SLOT_NEW_GLOBAL_REF).ok_or(Error::Null)?;
        let g = f(self.raw_env(), raw);
        if g.is_null() {
            return Err(Error::Null);
        }
        Ok(GlobalRef::new(JObject { raw: g }, self.get_java_vm()?))
    }

    pub(crate) fn delete_global_ref_raw(&self, raw: jobject) {
        if let Some(f) = self.fn_ptr::<extern "system" fn(*mut c_void, jobject)>(SLOT_DELETE_GLOBAL_REF) {
            f(self.raw_env(), raw);
        }
    }

    pub fn get_java_vm(&self) -> Result<JavaVM> {
        let f: extern "system" fn(*mut c_void, *mut *mut c_void) -> jint =
            self.fn_ptr(SLOT_GET_JAVA_VM).ok_or(Error::Null)?;
        let mut vm: *mut c_void = ptr::null_mut();
        let rc = f(self.raw_env(), &mut vm);
        if rc != JNI_OK || vm.is_null() {
            Err(Error::Java(rc))
        } else {
            Ok(JavaVM {
                vm_ptr: vm as *const *const c_void,
            })
        }
    }

    fn method_id(&self, class: jobject, name: &str, sig: &str, statik: bool) -> Result<*mut c_void> {
        let f: extern "system" fn(*mut c_void, jclass, *const c_char, *const c_char) -> jmethodID = if statik {
            self.fn_ptr(SLOT_GET_STATIC_METHOD_ID).ok_or(Error::Null)?
        } else {
            self.fn_ptr(SLOT_GET_METHOD_ID).ok_or(Error::Null)?
        };
        let n = std::ffi::CString::new(name).map_err(|e| Error::Invalid(e.to_string()))?;
        let s = std::ffi::CString::new(sig).map_err(|e| Error::Invalid(e.to_string()))?;
        let id = f(self.raw_env(), class, n.as_ptr(), s.as_ptr());
        if id.is_null() {
            Err(Error::Null)
        } else {
            Ok(id)
        }
    }

    pub fn call_method<T: JObjectRef>(
        &self,
        obj: &T,
        name: &str,
        sig: &str,
        args: &[JValue],
    ) -> Result<JValueOwned> {
        let raw_obj = objects::raw_of(obj);
        if raw_obj.is_null() {
            return Err(Error::Null);
        }
        let cls_f: extern "system" fn(*mut c_void, jobject) -> jclass =
            self.fn_ptr(SLOT_GET_OBJECT_CLASS).ok_or(Error::Null)?;
        let cls = cls_f(self.raw_env(), raw_obj);
        let mid = self.method_id(cls, name, sig, false)?;
        self.invoke_method(raw_obj, mid, sig, args, false)
    }

    pub fn call_static_method<T: JObjectRef>(
        &self,
        class: &T,
        name: &str,
        sig: &str,
        args: &[JValue],
    ) -> Result<JValueOwned> {
        let raw_cls = objects::raw_of(class);
        if raw_cls.is_null() {
            return Err(Error::Null);
        }
        let mid = self.method_id(raw_cls, name, sig, true)?;
        self.invoke_method(raw_cls, mid, sig, args, true)
    }

    fn invoke_method(
        &self,
        target: jobject,
        mid: *mut c_void,
        sig: &str,
        args: &[JValue],
        statik: bool,
    ) -> Result<JValueOwned> {
        let mut raw_args: Vec<jvalue> = args.iter().map(objects::jvalue_of).collect();
        let args_ptr = if raw_args.is_empty() { ptr::null_mut() } else { raw_args.as_mut_ptr() };
        let ret = sig.rsplit(')').next().unwrap_or("V").chars().next().unwrap_or('V');
        let raw = match (statik, ret) {
            (false, 'L') | (false, '[') => {
                let f: extern "system" fn(*mut c_void, jobject, jmethodID, *mut jvalue) -> jobject =
                    self.fn_ptr(SLOT_CALL_OBJECT_METHOD_A).ok_or(Error::Null)?;
                jvalue { l: f(self.raw_env(), target, mid, args_ptr) }
            }
            (false, 'Z') => {
                let f: extern "system" fn(*mut c_void, jobject, jmethodID, *mut jvalue) -> jboolean =
                    self.fn_ptr(SLOT_CALL_BOOLEAN_METHOD_A).ok_or(Error::Null)?;
                jvalue { z: f(self.raw_env(), target, mid, args_ptr) }
            }
            (false, 'I') | (false, 'B') | (false, 'C') | (false, 'S') => {
                let f: extern "system" fn(*mut c_void, jobject, jmethodID, *mut jvalue) -> jint =
                    self.fn_ptr(SLOT_CALL_INT_METHOD_A).ok_or(Error::Null)?;
                jvalue { i: f(self.raw_env(), target, mid, args_ptr) }
            }
            (false, 'J') => {
                let f: extern "system" fn(*mut c_void, jobject, jmethodID, *mut jvalue) -> jlong =
                    self.fn_ptr(SLOT_CALL_LONG_METHOD_A).ok_or(Error::Null)?;
                jvalue { j: f(self.raw_env(), target, mid, args_ptr) }
            }
            (false, _) => {
                let f: extern "system" fn(*mut c_void, jobject, jmethodID, *mut jvalue) =
                    self.fn_ptr(SLOT_CALL_VOID_METHOD_A).ok_or(Error::Null)?;
                f(self.raw_env(), target, mid, args_ptr);
                jvalue { j: 0 }
            }
            (true, 'L') | (true, '[') => {
                let f: extern "system" fn(*mut c_void, jclass, jmethodID, *mut jvalue) -> jobject =
                    self.fn_ptr(SLOT_CALL_STATIC_OBJECT_METHOD_A).ok_or(Error::Null)?;
                jvalue { l: f(self.raw_env(), target, mid, args_ptr) }
            }
            (true, 'Z') => {
                let f: extern "system" fn(*mut c_void, jclass, jmethodID, *mut jvalue) -> jboolean =
                    self.fn_ptr(SLOT_CALL_STATIC_BOOLEAN_METHOD_A).ok_or(Error::Null)?;
                jvalue { z: f(self.raw_env(), target, mid, args_ptr) }
            }
            (true, 'I') | (true, 'B') | (true, 'C') | (true, 'S') => {
                let f: extern "system" fn(*mut c_void, jclass, jmethodID, *mut jvalue) -> jint =
                    self.fn_ptr(SLOT_CALL_STATIC_INT_METHOD_A).ok_or(Error::Null)?;
                jvalue { i: f(self.raw_env(), target, mid, args_ptr) }
            }
            (true, 'J') => {
                let f: extern "system" fn(*mut c_void, jclass, jmethodID, *mut jvalue) -> jlong =
                    self.fn_ptr(SLOT_CALL_STATIC_LONG_METHOD_A).ok_or(Error::Null)?;
                jvalue { j: f(self.raw_env(), target, mid, args_ptr) }
            }
            (true, _) => {
                let f: extern "system" fn(*mut c_void, jclass, jmethodID, *mut jvalue) =
                    self.fn_ptr(SLOT_CALL_STATIC_VOID_METHOD_A).ok_or(Error::Null)?;
                f(self.raw_env(), target, mid, args_ptr);
                jvalue { j: 0 }
            }
        };
        Ok(JValueOwned::from_raw(raw))
    }
}

#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct JavaVM {
    /// JavaVM*：指向 JVM 提供的 `JNIInvokeInterface**`。
    vm_ptr: *const *const c_void,
}

// SAFETY: JavaVM 可在任意线程 attach；JVM 规范保证其生命周期与进程一致。
unsafe impl Send for JavaVM {}
// SAFETY: 同上，多线程共享 JavaVM 指针是 JNI 允许的。
unsafe impl Sync for JavaVM {}

impl JavaVM {
    fn slot(&self, idx: usize) -> *const c_void {
        if self.vm_ptr.is_null() {
            return ptr::null();
        }
        // SAFETY: vm_ptr 指向 JNIInvokeInterface*；槽位序号对照 NDK jni.h。
        let table = unsafe { *self.vm_ptr };
        unsafe { *table.cast::<*const c_void>().add(idx) }
    }

    fn fn_ptr<F: Copy>(&self, idx: usize) -> Option<F> {
        let p = self.slot(idx);
        if p.is_null() {
            None
        } else {
            // SAFETY: 槽位是 JNI 规范定义的函数指针，签名与调用处一致。
            Some(unsafe { std::mem::transmute_copy(&p) })
        }
    }

    pub fn get_env(&self) -> Result<JNIEnv<'static>> {
        let f: extern "system" fn(*const c_void, *mut *mut c_void, jint) -> jint =
            self.fn_ptr(VM_SLOT_GET_ENV).ok_or(Error::Null)?;
        let mut env_raw: *mut c_void = ptr::null_mut();
        let rc = f(self.vm_ptr as *const c_void, &mut env_raw, JNI_VERSION_1_6);
        if rc != JNI_OK || env_raw.is_null() {
            Err(Error::Java(rc))
        } else {
            Ok(JNIEnv {
                env_ptr: env_raw as *const *const c_void,
                _marker: PhantomData,
            })
        }
    }

    pub fn attach_current_thread(&self) -> Result<AttachGuard> {
        let f: extern "system" fn(*const c_void, *mut *mut c_void, *mut c_void) -> jint =
            self.fn_ptr(VM_SLOT_ATTACH_CURRENT_THREAD).ok_or(Error::Null)?;
        let mut env_raw: *mut c_void = ptr::null_mut();
        let rc = f(self.vm_ptr as *const c_void, &mut env_raw, ptr::null_mut());
        if rc != JNI_OK || env_raw.is_null() {
            Err(Error::Java(rc))
        } else {
            Ok(AttachGuard {
                vm: *self,
                env: JNIEnv {
                    env_ptr: env_raw as *const *const c_void,
                    _marker: PhantomData,
                },
            })
        }
    }
}

pub struct AttachGuard {
    vm: JavaVM,
    env: JNIEnv<'static>,
}

impl Deref for AttachGuard {
    type Target = JNIEnv<'static>;
    fn deref(&self) -> &Self::Target {
        &self.env
    }
}

impl DerefMut for AttachGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.env
    }
}

impl Drop for AttachGuard {
    fn drop(&mut self) {
        if let Some(f) = self
            .vm
            .fn_ptr::<extern "system" fn(*const c_void) -> jint>(VM_SLOT_DETACH_CURRENT_THREAD)
        {
            let _ = f(self.vm.vm_ptr as *const c_void);
        }
    }
}