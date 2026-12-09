#![allow(non_snake_case)]

use crate::hotspot_symbols::SymbolSession;
use crate::native_buffer::NativeBuffer;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::mem::{size_of, transmute_copy};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU8, Ordering};
use jni_sys::{JNIEnv, JavaVM, jint, jlong, jobject};

type Visit = unsafe extern "system" fn(*mut c_void);
type VisitHeap = unsafe extern "system" fn(usize, *mut c_void);

#[repr(i32)]
enum HeapVisit {
    Abort = 0x8000,
}

#[repr(C)]
struct HeapCallbacks {
    heapIteration:
        unsafe extern "system" fn(jlong, jlong, *mut jlong, jint, *mut c_void) -> HeapVisit,
    remaining: [usize; 15],
}

struct ClosureTemplate {
    memory: NativeBuffer,
    oopOffset: usize,
}

impl ClosureTemplate {
    unsafe fn resolve(
        symbols: &SymbolSession,
        name: &[u8],
        vtableName: &[u8],
        field: &[u8],
    ) -> Result<Self, &'static [u8]> {
        let typeId = symbols.typeId(name)?;
        let mut memory = NativeBuffer::allocate(symbols.property::<u64>(typeId, 2)? as usize)?;
        let oopOffset = symbols.memberOffset(typeId, field, size_of::<usize>())?;
        memory.write(0, symbols.find(vtableName)?.0)?;
        memory.write(oopOffset, 0usize)?;
        Ok(Self { memory, oopOffset })
    }

    fn bind(&self, oop: *mut u8) -> Result<NativeBuffer, &'static [u8]> {
        let mut memory = self.memory.duplicate()?;
        memory.write(self.oopOffset, oop)?;
        Ok(memory)
    }
}

struct Layout {
    heap: usize,
    narrowBase: usize,
    narrowShift: usize,
    storages: usize,
    storageCount: usize,
    storageSize: usize,
    oopSize: usize,
    oopVtable: NativeBuffer,
    object: ClosureTemplate,
    code: ClosureTemplate,
    loader: ClosureTemplate,
    visitHeap: VisitHeap,
    visitThreads: unsafe extern "system" fn(*mut c_void, *mut c_void),
    visitCode: Visit,
    visitLoaders: Visit,
    storageConstruct: unsafe extern "system" fn(*mut u8, usize, u32, bool),
    storageVisit: unsafe extern "system" fn(*mut u8, *mut c_void),
    storageDestroy: unsafe extern "system" fn(*mut u8),
    clearDerived: unsafe extern "system" fn(),
    updateDerived: unsafe extern "system" fn(),
    deoptimize: unsafe extern "system" fn(*mut JNIEnv, jobject),
}

struct LayoutCell(UnsafeCell<Option<Result<Layout, &'static [u8]>>>);
unsafe impl Sync for LayoutCell {}
static LAYOUT: LayoutCell = LayoutCell(UnsafeCell::new(None));
static STATE: AtomicU8 = AtomicU8::new(0);
static ACTIVE: AtomicPtr<Removal> = AtomicPtr::new(ptr::null_mut());

struct Removal {
    target: jobject,
    targetAddress: usize,
    narrowTarget: u32,
    layout: *const Layout,
    oop: NativeBuffer,
    object: NativeBuffer,
    code: NativeBuffer,
    loader: NativeBuffer,
    storage: NativeBuffer,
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

unsafe fn vtableSlot(
    symbols: &SymbolSession,
    typeName: &[u8],
    table: usize,
    function: usize,
) -> Result<usize, &'static [u8]> {
    let shape = symbols.property::<u32>(symbols.typeId(typeName)?, 16)?;
    let count = symbols.property::<u32>(shape, 12)? as usize;
    if count == 0 || count > 128 {
        return Err(b"Unsupported HotSpot virtual table shape\0");
    }
    let mut slot = None;
    for index in 0..count {
        if ptr::read((table as *const usize).add(index)) == function {
            if slot.is_some() {
                return Err(b"Ambiguous HotSpot virtual function slot\0");
            }
            slot = Some(index);
        }
    }
    slot.ok_or(b"Required HotSpot virtual function slot was not found\0")
}

unsafe fn resolve() -> Result<Layout, &'static [u8]> {
    let symbols = SymbolSession::open()?;
    let visitHeap = if ptr::read(symbols.find(b"UseG1GC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@G1CollectedHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else if ptr::read(symbols.find(b"UseParallelGC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@ParallelScavengeHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else if ptr::read(symbols.find(b"UseSerialGC\0")?.0 as *const bool) {
        symbols.function(b"?object_iterate@GenCollectedHeap@@UEAAXPEAVObjectClosure@@@Z\0")?
    } else {
        return Err(b"Object removal requires HotSpot 17 with G1, Parallel or Serial GC\0");
    };
    let basicType = symbols.typeId(b"BasicOopIterateClosure\0")?;
    let shape = symbols.property::<u32>(basicType, 16)?;
    let count = symbols.property::<u32>(shape, 12)? as usize;
    if count < 2 || count > 128 {
        return Err(b"Unsupported HotSpot oop closure virtual table\0");
    }
    let original = symbols.find(b"??_7BasicOopIterateClosure@@6B@\0")?.0;
    let verify = symbols.find(b"??_7VerifyOopClosure@@6B@\0")?.0;
    let wide = vtableSlot(
        &symbols,
        b"VerifyOopClosure\0",
        verify,
        symbols
            .find(b"?do_oop@VerifyOopClosure@@UEAAXPEAPEAVoopDesc@@@Z\0")?
            .0,
    )?;
    let narrow = vtableSlot(
        &symbols,
        b"VerifyOopClosure\0",
        verify,
        symbols
            .find(b"?do_oop@VerifyOopClosure@@UEAAXPEAW4narrowOop@@@Z\0")?
            .0,
    )?;
    let mode = vtableSlot(&symbols, b"BasicOopIterateClosure\0", original,
        symbols.find(b"?reference_iteration_mode@OopIterateClosure@@UEAA?AW4ReferenceIterationMode@1@XZ\0")?.0)?;
    if wide == narrow || wide == mode || narrow == mode || wide >= count || narrow >= count {
        return Err(b"Incompatible HotSpot oop closure virtual function layout\0");
    }
    let pureCall = ptr::read((original as *const usize).add(wide));
    if pureCall != ptr::read((original as *const usize).add(narrow))
        || (0..count).any(|index| {
            index != wide
                && index != narrow
                && ptr::read((original as *const usize).add(index)) == pureCall
        })
    {
        return Err(b"Unsupported abstract method in the HotSpot oop closure\0");
    }
    let mut oopVtable = NativeBuffer::allocate((count + 1) * size_of::<usize>())?;
    ptr::copy_nonoverlapping(
        (original as *const u8).sub(size_of::<usize>()),
        oopVtable.address,
        oopVtable.size,
    );
    oopVtable.write(
        (wide + 1) * size_of::<usize>(),
        clearWide as *const () as usize,
    )?;
    oopVtable.write(
        (narrow + 1) * size_of::<usize>(),
        clearNarrow as *const () as usize,
    )?;
    oopVtable.write(
        (mode + 1) * size_of::<usize>(),
        referenceMode as *const () as usize,
    )?;
    let narrowType = symbols.typeId(b"NarrowPtrStruct\0")?;
    let narrowOop = symbols
        .find(b"?_narrow_oop@CompressedOops@@0UNarrowPtrStruct@@A\0")?
        .0;
    let (storages, storageSize) = symbols.find(b"OopStorageSet::_storages\0")?;
    if storageSize == 0 || storageSize % size_of::<usize>() != 0 || storageSize > 4096 {
        return Err(b"Cannot resolve the HotSpot OopStorageSet size\0");
    }
    let object = ClosureTemplate::resolve(
        &symbols,
        b"ObjectToOopClosure\0",
        b"??_7ObjectToOopClosure@@6B@\0",
        b"_cl",
    )?;
    let mut code = ClosureTemplate::resolve(
        &symbols,
        b"CodeBlobToOopClosure\0",
        b"??_7CodeBlobToOopClosure@@6B@\0",
        b"_cl",
    )?;
    code.memory.write(
        symbols.memberOffset(
            symbols.typeId(b"CodeBlobToOopClosure\0")?,
            b"_fix_relocations",
            size_of::<bool>(),
        )?,
        true,
    )?;
    let mut loader = ClosureTemplate::resolve(
        &symbols,
        b"CLDToOopClosure\0",
        b"??_7CLDToOopClosure@@6B@\0",
        b"_oop_closure",
    )?;
    loader.memory.write(
        symbols.memberOffset(
            symbols.typeId(b"CLDToOopClosure\0")?,
            b"_cld_claim",
            size_of::<i32>(),
        )?,
        0i32,
    )?;
    Ok(Layout {
        heap: symbols.find(b"Universe::_collectedHeap\0")?.0,
        narrowBase: narrowOop + symbols.memberOffset(narrowType, b"_base", size_of::<usize>())?,
        narrowShift: narrowOop + symbols.memberOffset(narrowType, b"_shift", size_of::<u32>())?,
        storages, storageCount: storageSize / size_of::<usize>(),
        storageSize: symbols.property::<u64>(symbols.typeId(b"OopStorage::BasicParState\0")?, 2)? as usize,
        oopSize: symbols.property::<u64>(basicType, 2)? as usize,
        oopVtable, object, code, loader, visitHeap,
        visitThreads: symbols.function(b"?oops_do@Threads@@SAXPEAVOopClosure@@PEAVCodeBlobClosure@@@Z\0")?,
        visitCode: symbols.function(b"?blobs_do@CodeCache@@SAXPEAVCodeBlobClosure@@@Z\0")?,
        visitLoaders: symbols.function(b"?cld_do@ClassLoaderDataGraph@@SAXPEAVCLDClosure@@@Z\0")?,
        storageConstruct: symbols.function(b"??0BasicParState@OopStorage@@QEAA@PEBV1@I_N@Z\0")?,
        storageVisit: symbols.function(b"??$iterate@$0A@V?$OopFn@VOopClosure@@@OopStorage@@@BasicParState@OopStorage@@QEAAXV?$OopFn@VOopClosure@@@1@@Z\0")?,
        storageDestroy: symbols.function(b"??1BasicParState@OopStorage@@QEAA@XZ\0")?,
        clearDerived: symbols.function(b"?clear@DerivedPointerTable@@SAXXZ\0")?,
        updateDerived: symbols.function(b"?update_pointers@DerivedPointerTable@@SAXXZ\0")?,
        deoptimize: symbols.function(b"WB_DeoptimizeAll\0")?,
    })
}

unsafe extern "system" fn clearWide(_: *mut c_void, slot: *mut usize) {
    let removal = ACTIVE.load(Ordering::Acquire);
    if !removal.is_null() && ptr::read(slot) == (*removal).targetAddress {
        ptr::write(slot, 0);
        (*removal).count += 1;
    }
}

unsafe extern "system" fn clearNarrow(_: *mut c_void, slot: *mut u32) {
    let removal = ACTIVE.load(Ordering::Acquire);
    if !removal.is_null() && ptr::read(slot) == (*removal).narrowTarget {
        ptr::write(slot, 0);
        (*removal).count += 1;
    }
}

unsafe extern "system" fn referenceMode(_: *mut c_void) -> jint {
    2
}

unsafe extern "system" fn atSafepoint(
    _: jlong,
    _: jlong,
    _: *mut jlong,
    _: jint,
    data: *mut c_void,
) -> HeapVisit {
    let removal = data.cast::<Removal>();
    if (*removal).completed {
        return HeapVisit::Abort;
    }
    let layout = &*(*removal).layout;
    (*removal).targetAddress = ptr::read((*removal).target.cast::<usize>());
    let base = ptr::read(layout.narrowBase as *const usize);
    let shift = ptr::read(layout.narrowShift as *const u32);
    (*removal).narrowTarget = (*removal)
        .targetAddress
        .wrapping_sub(base)
        .wrapping_shr(shift) as u32;
    (layout.visitHeap)(
        ptr::read(layout.heap as *const usize),
        (*removal).object.address.cast(),
    );
    (layout.visitCode)((*removal).code.address.cast());
    (layout.visitLoaders)((*removal).loader.address.cast());
    for index in 0..layout.storageCount {
        let storage = ptr::read((layout.storages as *const usize).add(index));
        if storage != 0 {
            (layout.storageConstruct)((*removal).storage.address, storage, 1, false);
            (layout.storageVisit)((*removal).storage.address, (*removal).oop.address.cast());
            (layout.storageDestroy)((*removal).storage.address);
        }
    }
    (layout.clearDerived)();
    (layout.visitThreads)((*removal).oop.address.cast(), ptr::null_mut());
    (layout.updateDerived)();
    (*removal).completed = true;
    HeapVisit::Abort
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
    let mut oop = NativeBuffer::allocate(layout.oopSize)?;
    oop.write(0, layout.oopVtable.address.add(size_of::<usize>()))?;
    let mut removal = Removal {
        target: ptr::null_mut(),
        targetAddress: 0,
        narrowTarget: 0,
        layout,
        object: layout.object.bind(oop.address)?,
        code: layout.code.bind(oop.address)?,
        loader: layout.loader.bind(oop.address)?,
        storage: NativeBuffer::allocate(layout.storageSize)?,
        oop,
        completed: false,
        count: 0,
    };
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
        *const HeapCallbacks,
        *mut c_void,
    ) -> jint = transmute_copy(&*table.add(115));
    let dispose: unsafe extern "system" fn(*mut c_void) -> jint = transmute_copy(&*table.add(126));
    let mut error = addCapabilities(jvmti, [1u32, 0, 0, 0].as_ptr());
    let target = ((*(*environment)).v1_1.GetObjectArrayElement)(environment, arguments, 0);
    removal.target = target;
    removal.completed = target.is_null();
    if error == 0 && !target.is_null() {
        error = forceGc(jvmti);
        if error == 0 {
            (layout.deoptimize)(environment, ptr::null_mut());
            let callbacks = HeapCallbacks {
                heapIteration: atSafepoint,
                remaining: [0; 15],
            };
            if ACTIVE
                .compare_exchange(
                    ptr::null_mut(),
                    &mut removal,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                error = iterate(
                    jvmti,
                    0,
                    ptr::null_mut(),
                    &callbacks,
                    (&mut removal as *mut Removal).cast(),
                );
                ACTIVE.store(ptr::null_mut(), Ordering::Release);
            } else {
                error = 113;
            }
        }
    }
    if !target.is_null() {
        ((*(*environment)).v1_1.DeleteLocalRef)(environment, target);
    }
    let collectionError = if error == 0 && removal.completed {
        forceGc(jvmti)
    } else {
        0
    };
    let disposeError = dispose(jvmti);
    if error != 0 || !removal.completed || collectionError != 0 || disposeError != 0 {
        crate::log::error(format_args!(
            "Object removal errors: operation={}, collection={}, disposal={}",
            error, collectionError, disposeError
        ));
        return Err(if error != 0 || !removal.completed {
            b"JVMTI could not complete object removal\0".as_slice()
        } else if collectionError != 0 {
            b"References were cleared, but follow-up garbage collection failed\0".as_slice()
        } else {
            b"References were cleared and GC completed, but JVMTI disposal failed\0".as_slice()
        });
    }
    crate::log::info(format_args!(
        "Cleared {} object reference slots and completed follow-up GC",
        removal.count
    ));
    Ok(())
}
