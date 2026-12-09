#![allow(non_snake_case)]

use crate::hotspot_symbols::SymbolSession;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::mem::{transmute_copy, zeroed};
use core::ptr;
use core::sync::atomic::{AtomicU8, Ordering};
use jni_sys::{JNIEnv, JavaVM, jint, jlong, jobject};

type Visit = unsafe extern "system" fn(*mut c_void);
type VisitHeap = unsafe extern "system" fn(usize, *mut c_void);

struct Layout {
    heap: usize,
    narrowOop: usize,
    storages: usize,
    storageCount: usize,
    objectVtable: usize,
    codeVtable: usize,
    visitHeap: VisitHeap,
    visitThreads: unsafe extern "system" fn(*mut c_void, *mut c_void),
    visitCode: Visit,
    visitLoaders: Visit,
    visitLoaderOops: unsafe extern "system" fn(usize, *mut c_void, jint, bool),
    storageConstruct: unsafe extern "system" fn(*mut usize, usize, u32, bool),
    storageVisit: unsafe extern "system" fn(*mut usize, *mut c_void),
    storageDestroy: unsafe extern "system" fn(*mut usize),
    clearDerived: unsafe extern "system" fn(),
    updateDerived: unsafe extern "system" fn(),
    deoptimize: unsafe extern "system" fn(*mut JNIEnv, jobject),
}

struct LayoutCell(UnsafeCell<Option<Result<Layout, &'static [u8]>>>);
unsafe impl Sync for LayoutCell {}
static LAYOUT: LayoutCell = LayoutCell(UnsafeCell::new(None));
static STATE: AtomicU8 = AtomicU8::new(0);

#[repr(C)]
struct OopClosure {
    vtable: *const usize,
    discoverer: usize,
    target: usize,
    narrowTarget: u32,
    count: u64,
    layout: *const Layout,
}

#[repr(C)]
struct ObjectClosure {
    vtable: usize,
    closure: *mut OopClosure,
}

#[repr(C)]
struct CodeClosure {
    vtable: usize,
    closure: *mut OopClosure,
    fixRelocations: bool,
}

#[repr(C)]
struct LoaderClosure {
    vtable: *const usize,
    closure: *mut OopClosure,
}

struct Removal {
    target: jobject,
    layout: *const Layout,
    completed: bool,
    count: u64,
}

unsafe fn layout() -> Result<&'static Layout, &'static [u8]> {
    if STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        *LAYOUT.0.get() = Some(resolve());
        STATE.store(2, Ordering::Release);
    }
    while STATE.load(Ordering::Acquire) != 2 {
        core::hint::spin_loop();
    }
    match (&*LAYOUT.0.get()).as_ref().unwrap() {
        Ok(layout) => Ok(layout),
        Err(message) => Err(message),
    }
}

unsafe fn resolve() -> Result<Layout, &'static [u8]> {
    let symbols = SymbolSession::open()?;
    symbols.requireSize(b"OopStorage::BasicParState\0", 48)?;
    symbols.requireSize(b"OopIterateClosure\0", 16)?;
    symbols.requireSize(b"ObjectToOopClosure\0", 16)?;
    symbols.requireSize(b"CodeBlobToOopClosure\0", 24)?;
    symbols.requireSize(b"NarrowPtrStruct\0", 16)?;
    let heap = symbols
        .find(b"?_collectedHeap@Universe@@0PEAVCollectedHeap@@EA\0")?
        .0;
    let narrowOop = symbols
        .find(b"?_narrow_oop@CompressedOops@@0UNarrowPtrStruct@@A\0")?
        .0;
    let (storages, storageSize) = symbols.find(b"OopStorageSet::_storages\0")?;
    if storageSize == 0 || storageSize % 8 != 0 || storageSize > 512 {
        return Err(b"Cannot resolve the HotSpot OopStorageSet size\0");
    }
    let visitHeap = if ptr::read(symbols.find(b"UseG1GC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@G1CollectedHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else if ptr::read(symbols.find(b"UseParallelGC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@ParallelScavengeHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else if ptr::read(symbols.find(b"UseSerialGC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@GenCollectedHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else {
        return Err(b"Object removal requires HotSpot 17 with G1, Parallel or Serial GC\0");
    };
    Ok(Layout {
        heap, narrowOop, storages, storageCount: storageSize / 8, visitHeap,
        objectVtable: symbols.find(b"??_7ObjectToOopClosure@@6B@\0")?.0,
        codeVtable: symbols.find(b"??_7CodeBlobToOopClosure@@6B@\0")?.0,
        visitThreads: symbols.function(b"?oops_do@Threads@@SAXPEAVOopClosure@@PEAVCodeBlobClosure@@@Z\0")?,
        visitCode: symbols.function(b"?blobs_do@CodeCache@@SAXPEAVCodeBlobClosure@@@Z\0")?,
        visitLoaders: symbols.function(b"?cld_do@ClassLoaderDataGraph@@SAXPEAVCLDClosure@@@Z\0")?,
        visitLoaderOops: symbols.function(b"?oops_do@ClassLoaderData@@QEAAXPEAVOopClosure@@H_N@Z\0")?,
        storageConstruct: symbols.function(b"??0BasicParState@OopStorage@@QEAA@PEBV1@I_N@Z\0")?,
        storageVisit: symbols.function(b"??$iterate@$0A@V?$OopFn@VOopClosure@@@OopStorage@@@BasicParState@OopStorage@@QEAAXV?$OopFn@VOopClosure@@@1@@Z\0")?,
        storageDestroy: symbols.function(b"??1BasicParState@OopStorage@@QEAA@XZ\0")?,
        clearDerived: symbols.function(b"?clear@DerivedPointerTable@@SAXXZ\0")?,
        updateDerived: symbols.function(b"?update_pointers@DerivedPointerTable@@SAXXZ\0")?,
        deoptimize: symbols.function(b"WB_DeoptimizeAll\0")?,
    })
}

unsafe extern "system" fn clearWide(closure: *mut OopClosure, slot: *mut usize) {
    if ptr::read(slot) == (*closure).target {
        ptr::write(slot, 0);
        (*closure).count += 1;
    }
}

unsafe extern "system" fn clearNarrow(closure: *mut OopClosure, slot: *mut u32) {
    if ptr::read(slot) == (*closure).narrowTarget {
        ptr::write(slot, 0);
        (*closure).count += 1;
    }
}

unsafe extern "system" fn referenceMode(_: *mut OopClosure) -> jint {
    2
}
unsafe extern "system" fn metadata(_: *mut OopClosure) -> bool {
    false
}
unsafe extern "system" fn ignoreMetadata(_: *mut OopClosure, _: usize) {}

unsafe extern "system" fn visitLoader(closure: *mut LoaderClosure, loader: usize) {
    let oopClosure = (*closure).closure;
    ((*(*oopClosure).layout).visitLoaderOops)(loader, oopClosure.cast(), 0, true);
}

unsafe extern "system" fn atSafepoint(
    _: jlong,
    _: jlong,
    _: *mut jlong,
    _: jint,
    data: *mut c_void,
) -> jint {
    let removal = &mut *data.cast::<Removal>();
    if removal.completed {
        return 0x8000;
    }
    let layout = &*removal.layout;
    let target = ptr::read(removal.target.cast::<usize>());
    let base = ptr::read(layout.narrowOop as *const usize);
    let shift = ptr::read((layout.narrowOop + 8) as *const u32);
    let oopVtable = [
        clearNarrow as *const () as usize,
        clearWide as *const () as usize,
        referenceMode as *const () as usize,
        metadata as *const () as usize,
        ignoreMetadata as *const () as usize,
        ignoreMetadata as *const () as usize,
    ];
    let loaderVtable = [visitLoader as *const () as usize];
    let mut closure = OopClosure {
        vtable: oopVtable.as_ptr(),
        discoverer: 0,
        target,
        narrowTarget: target.wrapping_sub(base).wrapping_shr(shift) as u32,
        count: 0,
        layout,
    };
    let mut objects = ObjectClosure {
        vtable: layout.objectVtable,
        closure: &mut closure,
    };
    (layout.visitHeap)(
        ptr::read(layout.heap as *const usize),
        (&mut objects as *mut ObjectClosure).cast(),
    );
    let mut code = CodeClosure {
        vtable: layout.codeVtable,
        closure: &mut closure,
        fixRelocations: true,
    };
    (layout.visitCode)((&mut code as *mut CodeClosure).cast());
    let mut loaders = LoaderClosure {
        vtable: loaderVtable.as_ptr(),
        closure: &mut closure,
    };
    (layout.visitLoaders)((&mut loaders as *mut LoaderClosure).cast());
    for index in 0..layout.storageCount {
        let storage = ptr::read((layout.storages as *const usize).add(index));
        if storage != 0 {
            let mut state = [0usize; 6];
            (layout.storageConstruct)(state.as_mut_ptr(), storage, 1, false);
            (layout.storageVisit)(state.as_mut_ptr(), (&mut closure as *mut OopClosure).cast());
            (layout.storageDestroy)(state.as_mut_ptr());
        }
    }
    (layout.clearDerived)();
    (layout.visitThreads)((&mut closure as *mut OopClosure).cast(), ptr::null_mut());
    (layout.updateDerived)();
    removal.count = closure.count;
    removal.completed = true;
    0x8000
}

pub unsafe fn remove(environment: *mut JNIEnv, arguments: jobject) -> jobject {
    let message = match execute(environment, arguments) {
        Ok(()) => b"removed\0".as_slice(),
        Err(message) => message,
    };
    ((*(*environment)).v1_1.NewStringUTF)(environment, message.as_ptr().cast())
}

unsafe fn execute(environment: *mut JNIEnv, arguments: jobject) -> Result<(), &'static [u8]> {
    if arguments.is_null() || ((*(*environment)).v1_1.GetArrayLength)(environment, arguments) != 1 {
        return Err(b"removeObject requires exactly one object\0");
    }
    let layout = layout()?;
    let mut vm: *mut JavaVM = ptr::null_mut();
    if ((*(*environment)).v1_2.GetJavaVM)(environment, &mut vm) != 0 {
        return Err(b"Cannot obtain JavaVM for object removal\0");
    }
    let mut jvmti: *mut c_void = ptr::null_mut();
    if ((*(*vm)).v1_2.GetEnv)(vm, &mut jvmti, 0x30010200) != 0 || jvmti.is_null() {
        return Err(b"Cannot obtain JVMTI for object removal\0");
    }
    let table = ptr::read(jvmti.cast::<*const usize>());
    let addCapabilities: unsafe extern "system" fn(*mut c_void, *const u32) -> jint =
        transmute_copy(&*table.add(141));
    let forceGc: unsafe extern "system" fn(*mut c_void) -> jint = transmute_copy(&*table.add(107));
    let iterate: unsafe extern "system" fn(
        *mut c_void,
        jint,
        jobject,
        *const usize,
        *mut c_void,
    ) -> jint = transmute_copy(&*table.add(115));
    let dispose: unsafe extern "system" fn(*mut c_void) -> jint = transmute_copy(&*table.add(126));
    let mut error = addCapabilities(jvmti, [1u32, 0, 0, 0].as_ptr());
    let target = ((*(*environment)).v1_1.GetObjectArrayElement)(environment, arguments, 0);
    let mut removal = Removal {
        target,
        layout,
        completed: target.is_null(),
        count: 0,
    };
    if error == 0 && !target.is_null() {
        error = forceGc(jvmti);
        if error == 0 {
            (layout.deoptimize)(environment, ptr::null_mut());
            let mut callbacks: [usize; 16] = zeroed();
            callbacks[0] = atSafepoint as *const () as usize;
            error = iterate(
                jvmti,
                0,
                ptr::null_mut(),
                callbacks.as_ptr(),
                (&mut removal as *mut Removal).cast(),
            );
        }
    }
    if !target.is_null() {
        ((*(*environment)).v1_1.DeleteLocalRef)(environment, target);
    }
    dispose(jvmti);
    if error != 0 || !removal.completed {
        crate::log::error(format_args!("Object removal JVMTI error: {}", error));
        return Err(b"JVMTI could not complete object removal\0");
    }
    crate::log::info(format_args!(
        "Cleared {} object reference slots",
        removal.count
    ));
    Ok(())
}
