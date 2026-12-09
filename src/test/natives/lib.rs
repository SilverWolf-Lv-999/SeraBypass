#![no_std]
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use core::ptr;
use jni_sys::{JNIEnv, jboolean, jclass, jlong, jobject};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_io_github_seraphina_utility_jvm_fixture_NativeReferences_create(
    environment: *mut JNIEnv,
    _: jclass,
    target: jobject,
    weak: jboolean,
) -> jlong {
    let handle = if weak {
        ((*(*environment)).v1_2.NewWeakGlobalRef)(environment, target)
    } else {
        ((*(*environment)).v1_1.NewGlobalRef)(environment, target)
    };
    handle as jlong
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_io_github_seraphina_utility_jvm_fixture_NativeReferences_clearedAndRelease(
    environment: *mut JNIEnv,
    _: jclass,
    value: jlong,
    weak: jboolean,
) -> jboolean {
    let handle = value as jobject;
    let cleared = ((*(*environment)).v1_1.IsSameObject)(environment, handle, ptr::null_mut());
    if weak {
        ((*(*environment)).v1_2.DeleteWeakGlobalRef)(environment, handle);
    } else {
        ((*(*environment)).v1_1.DeleteGlobalRef)(environment, handle);
    }
    cleared
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_io_github_seraphina_utility_jvm_fixture_NativeReferences_holdLocal(
    environment: *mut JNIEnv,
    _: jclass,
    target: jobject,
    ready: jobject,
    release: jobject,
) -> jboolean {
    let jni = &(*(*environment)).v1_1;
    let local = ((*(*environment)).v1_2.NewLocalRef)(environment, target);
    let latchClass = (jni.GetObjectClass)(environment, ready);
    let countDown = (jni.GetMethodID)(
        environment,
        latchClass,
        c"countDown".as_ptr(),
        c"()V".as_ptr(),
    );
    let wait = (jni.GetMethodID)(environment, latchClass, c"await".as_ptr(), c"()V".as_ptr());
    (jni.CallVoidMethodA)(environment, ready, countDown, ptr::null());
    (jni.CallVoidMethodA)(environment, release, wait, ptr::null());
    let cleared = (jni.IsSameObject)(environment, local, ptr::null_mut())
        && (jni.IsSameObject)(environment, target, ptr::null_mut());
    (jni.DeleteLocalRef)(environment, local);
    (jni.DeleteLocalRef)(environment, latchClass);
    cleared
}
