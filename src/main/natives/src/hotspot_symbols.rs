#![allow(non_snake_case)]

use core::ffi::c_void;
use core::mem::{size_of, zeroed};
use core::ptr;

#[repr(C)]
struct SymbolInfo {
    sizeOfStruct: u32,
    typeIndex: u32,
    reserved: [u64; 2],
    index: u32,
    size: u32,
    modBase: u64,
    flags: u32,
    value: u64,
    address: u64,
    register: u32,
    scope: u32,
    tag: u32,
    nameLen: u32,
    maxNameLen: u32,
    name: [u8; 1024],
}

pub struct SymbolSession {
    process: *mut c_void,
    module: u64,
    options: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, processId: u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    fn GetLastError() -> u32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[link(name = "dbghelp")]
unsafe extern "system" {
    fn SymInitializeW(process: *mut c_void, path: *const u16, invade: i32) -> i32;
    fn SymLoadModuleExW(
        process: *mut c_void,
        file: *mut c_void,
        image: *const u16,
        name: *const u16,
        base: u64,
        size: u32,
        data: *mut c_void,
        flags: u32,
    ) -> u64;
    fn SymFromName(process: *mut c_void, name: *const u8, info: *mut SymbolInfo) -> i32;
    fn SymGetTypeFromName(
        process: *mut c_void,
        module: u64,
        name: *const u8,
        info: *mut SymbolInfo,
    ) -> i32;
    fn SymGetTypeInfo(
        process: *mut c_void,
        module: u64,
        typeId: u32,
        query: u32,
        value: *mut c_void,
    ) -> i32;
    fn SymCleanup(process: *mut c_void) -> i32;
    fn SymGetOptions() -> u32;
    fn SymSetOptions(options: u32) -> u32;
}

impl SymbolSession {
    pub unsafe fn open() -> Result<Self, &'static [u8]> {
        let module = GetModuleHandleW([106, 118, 109, 46, 100, 108, 108, 0].as_ptr());
        let mut path = [0u16; 32768];
        let length = GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32);
        if module.is_null() || length == 0 || length as usize >= path.len() {
            return Err(b"Cannot locate the running HotSpot image\0");
        }
        let process = OpenProcess(0x410, 0, GetCurrentProcessId());
        if process.is_null() {
            return Err(b"Cannot open the current process for HotSpot symbols\0");
        }
        let mut searchPath = path;
        if let Some(index) = searchPath[..length as usize]
            .iter()
            .rposition(|value| *value == 92 || *value == 47)
        {
            searchPath[index] = 0;
        }
        let options = SymGetOptions();
        SymSetOptions((options & !(2 | 0x40)) | 0x80600);
        if SymInitializeW(process, searchPath.as_ptr(), 0) == 0 {
            SymSetOptions(options);
            CloseHandle(process);
            return Err(b"Cannot initialize HotSpot symbol resolution\0");
        }
        let loaded = SymLoadModuleExW(
            process,
            ptr::null_mut(),
            path.as_ptr(),
            ptr::null(),
            module as u64,
            0,
            ptr::null_mut(),
            0,
        );
        if loaded == 0 {
            SymCleanup(process);
            SymSetOptions(options);
            CloseHandle(process);
            return Err(b"Cannot load matching HotSpot symbols; install the matching jvm.pdb\0");
        }
        Ok(Self {
            process,
            module: loaded,
            options,
        })
    }

    pub unsafe fn find(&self, name: &[u8]) -> Result<(usize, usize), &'static [u8]> {
        let mut info: SymbolInfo = zeroed();
        info.sizeOfStruct = 88;
        info.maxNameLen = info.name.len() as u32;
        if name.last() != Some(&0)
            || SymFromName(self.process, name.as_ptr(), &mut info) == 0
            || info.address == 0
            || info.modBase != self.module
        {
            crate::log::error(format_args!(
                "Missing HotSpot symbol: {} (error {})",
                core::str::from_utf8(&name[..name.len() - 1]).unwrap_or("unknown"),
                GetLastError()
            ));
            return Err(b"Required HotSpot symbol unavailable; install the matching jvm.pdb\0");
        }
        Ok((info.address as usize, info.size as usize))
    }

    pub unsafe fn function<T: Copy>(&self, name: &[u8]) -> Result<T, &'static [u8]> {
        let (address, _) = self.find(name)?;
        if size_of::<T>() != size_of::<usize>() {
            return Err(b"Invalid HotSpot function pointer size\0");
        }
        Ok(core::mem::transmute_copy(&address))
    }

    pub unsafe fn typeId(&self, name: &[u8]) -> Result<u32, &'static [u8]> {
        let mut info: SymbolInfo = zeroed();
        info.sizeOfStruct = 88;
        info.maxNameLen = info.name.len() as u32;
        if SymGetTypeFromName(self.process, self.module, name.as_ptr(), &mut info) == 0 {
            crate::log::error(format_args!(
                "Missing HotSpot type: {}",
                core::str::from_utf8(&name[..name.len() - 1]).unwrap_or("unknown")
            ));
            return Err(b"HotSpot type information is unavailable or incompatible; install the matching jvm.pdb\0");
        }
        Ok(info.typeIndex)
    }

    pub unsafe fn property<T: Copy + Default>(
        &self,
        typeId: u32,
        query: u32,
    ) -> Result<T, &'static [u8]> {
        let mut value = T::default();
        if SymGetTypeInfo(
            self.process,
            self.module,
            typeId,
            query,
            (&mut value as *mut T).cast(),
        ) == 0
        {
            return Err(b"Required HotSpot type property is unavailable in the matching PDB\0");
        }
        Ok(value)
    }

    pub unsafe fn memberOffset(
        &self,
        typeId: u32,
        name: &[u8],
        expectedSize: usize,
    ) -> Result<usize, &'static [u8]> {
        let count: u32 = self.property(typeId, 13)?;
        if count > 128 {
            return Err(b"HotSpot type has too many members for layout resolution\0");
        }
        let mut children = [0u32; 130];
        children[0] = count;
        if SymGetTypeInfo(
            self.process,
            self.module,
            typeId,
            7,
            children.as_mut_ptr().cast(),
        ) == 0
        {
            return Err(b"Cannot resolve HotSpot type members\0");
        }
        for child in &children[2..2 + count as usize] {
            let Ok(address) = self.property::<usize>(*child, 1) else {
                continue;
            };
            let wide = address as *const u16;
            if wide.is_null() {
                continue;
            }
            let matches = name
                .iter()
                .enumerate()
                .all(|(index, value)| ptr::read(wide.add(index)) == *value as u16)
                && ptr::read(wide.add(name.len())) == 0;
            LocalFree(wide.cast_mut().cast());
            if matches {
                let memberType = self.property::<u32>(*child, 4)?;
                if self.property::<u64>(memberType, 2)? as usize != expectedSize {
                    return Err(b"HotSpot member type is incompatible with the native operation\0");
                }
                return Ok(self.property::<u32>(*child, 10)? as usize);
            }
        }
        Err(b"Required HotSpot member offset is unavailable\0")
    }
}

impl Drop for SymbolSession {
    fn drop(&mut self) {
        unsafe {
            SymCleanup(self.process);
            SymSetOptions(self.options);
            CloseHandle(self.process);
        }
    }
}
