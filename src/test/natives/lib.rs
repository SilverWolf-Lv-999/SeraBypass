#![no_std]
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use core::sync::atomic::{AtomicBool, Ordering};
use core::{ffi::c_void, mem::transmute_copy, ptr};
use jni_sys::{JNIEnv, JavaVM, jboolean, jclass, jint, jlong, jobject};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateThread(
        attributes: *mut c_void,
        stackSize: usize,
        start: unsafe extern "system" fn(*mut c_void) -> u32,
        argument: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> *mut c_void;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

struct AttachedProbe {
    vm: *mut JavaVM,
    target: jobject,
    ready: jobject,
    release: jobject,
    cleared: AtomicBool,
}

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
    let mut vm: *mut JavaVM = ptr::null_mut();
    let mut jvmti: *mut c_void = ptr::null_mut();
    if ((*(*environment)).v1_2.GetJavaVM)(environment, &mut vm) != 0
        || ((*(*vm)).v1_2.GetEnv)(vm, &mut jvmti, 0x30010200) != 0
    {
        return false;
    }
    let table = ptr::read(jvmti.cast::<*const usize>());
    let capabilities: unsafe extern "system" fn(*mut c_void, *const u32) -> jint =
        transmute_copy(&*table.add(141));
    let setTag: unsafe extern "system" fn(*mut c_void, jobject, jlong) -> jint =
        transmute_copy(&*table.add(106));
    let taggedObjects: unsafe extern "system" fn(
        *mut c_void,
        jint,
        *const jlong,
        *mut jint,
        *mut *mut jobject,
        *mut *mut jlong,
    ) -> jint = transmute_copy(&*table.add(113));
    let deallocate: unsafe extern "system" fn(*mut c_void, *mut c_void) -> jint =
        transmute_copy(&*table.add(46));
    let dispose: unsafe extern "system" fn(*mut c_void) -> jint = transmute_copy(&*table.add(126));
    let mut count = 0;
    let mut objects: *mut jobject = ptr::null_mut();
    let mut tags: *mut jlong = ptr::null_mut();
    if capabilities(jvmti, [1u32, 0, 0, 0].as_ptr()) != 0
        || setTag(jvmti, target, 1) != 0
        || taggedObjects(
            jvmti,
            1,
            [1i64].as_ptr(),
            &mut count,
            &mut objects,
            &mut tags,
        ) != 0
        || count != 1
    {
        if !objects.is_null() {
            deallocate(jvmti, objects.cast());
        }
        if !tags.is_null() {
            deallocate(jvmti, tags.cast());
        }
        dispose(jvmti);
        return false;
    }
    let mut locals = [[ptr::null_mut(); 160]; 3];
    for frame in &mut locals {
        if ((*(*environment)).v1_2.PushLocalFrame)(environment, frame.len() as i32) != 0 {
            return false;
        }
        for local in frame {
            *local = ((*(*environment)).v1_2.NewLocalRef)(environment, target);
        }
    }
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
    let mut cleared = (jni.IsSameObject)(environment, target, ptr::null_mut());
    for frame in locals.iter().rev() {
        for local in frame {
            cleared &= (jni.IsSameObject)(environment, *local, ptr::null_mut());
        }
        ((*(*environment)).v1_2.PopLocalFrame)(environment, ptr::null_mut());
    }
    cleared &= (jni.IsSameObject)(environment, *objects, ptr::null_mut());
    (jni.DeleteLocalRef)(environment, *objects);
    deallocate(jvmti, objects.cast());
    deallocate(jvmti, tags.cast());
    dispose(jvmti);
    cleared
}

unsafe extern "system" fn attachedWorker(data: *mut c_void) -> u32 {
    let probe = &*data.cast::<AttachedProbe>();
    let mut environment: *mut c_void = ptr::null_mut();
    if ((*(*probe.vm)).v1_4.AttachCurrentThreadAsDaemon)(
        probe.vm,
        &mut environment,
        ptr::null_mut(),
    ) == 0
    {
        let cleared = Java_io_github_seraphina_utility_jvm_fixture_NativeReferences_holdLocal(
            environment.cast(),
            ptr::null_mut(),
            probe.target,
            probe.ready,
            probe.release,
        );
        probe.cleared.store(cleared, Ordering::Release);
        ((*(*probe.vm)).v1_1.DetachCurrentThread)(probe.vm);
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_io_github_seraphina_utility_jvm_fixture_NativeReferences_holdAttached(
    environment: *mut JNIEnv,
    _: jclass,
    target: jobject,
    ready: jobject,
    release: jobject,
) -> jboolean {
    let mut vm: *mut JavaVM = ptr::null_mut();
    if ((*(*environment)).v1_2.GetJavaVM)(environment, &mut vm) != 0 {
        return false;
    }
    let jni = &(*(*environment)).v1_1;
    let mut probe = AttachedProbe {
        vm,
        target: (jni.NewGlobalRef)(environment, target),
        ready: (jni.NewGlobalRef)(environment, ready),
        release: (jni.NewGlobalRef)(environment, release),
        cleared: AtomicBool::new(false),
    };
    let thread = CreateThread(
        ptr::null_mut(),
        0,
        attachedWorker,
        (&mut probe as *mut AttachedProbe).cast(),
        0,
        ptr::null_mut(),
    );
    if !thread.is_null() {
        WaitForSingleObject(thread, u32::MAX);
        CloseHandle(thread);
    }
    (jni.DeleteGlobalRef)(environment, probe.target);
    (jni.DeleteGlobalRef)(environment, probe.ready);
    (jni.DeleteGlobalRef)(environment, probe.release);
    probe.cleared.load(Ordering::Acquire)
}
