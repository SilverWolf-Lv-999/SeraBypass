#![allow(non_snake_case)]

use core::ffi::c_void;
use core::{mem, ptr};

pub struct NativeBuffer {
    pub address: *mut u8,
    pub size: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcessHeap() -> *mut c_void;
    fn HeapAlloc(heap: *mut c_void, flags: u32, size: usize) -> *mut c_void;
    fn HeapFree(heap: *mut c_void, flags: u32, memory: *mut c_void) -> i32;
}

impl NativeBuffer {
    pub fn allocate(size: usize) -> Result<Self, &'static [u8]> {
        if size == 0 || size > 65536 {
            return Err(b"Invalid HotSpot native buffer size\0");
        }
        let address = unsafe { HeapAlloc(GetProcessHeap(), 8, size).cast::<u8>() };
        if address.is_null() {
            return Err(b"Cannot allocate HotSpot native buffer\0");
        }
        Ok(Self { address, size })
    }

    pub fn write<T: Copy>(&mut self, offset: usize, value: T) -> Result<(), &'static [u8]> {
        if offset
            .checked_add(mem::size_of::<T>())
            .is_none_or(|end| end > self.size)
        {
            return Err(b"HotSpot member offset exceeds its native type size\0");
        }
        unsafe {
            ptr::write_unaligned(self.address.add(offset).cast::<T>(), value);
        }
        Ok(())
    }

    pub fn duplicate(&self) -> Result<Self, &'static [u8]> {
        let copy = Self::allocate(self.size)?;
        unsafe {
            ptr::copy_nonoverlapping(self.address, copy.address, self.size);
        }
        Ok(copy)
    }
}

impl Drop for NativeBuffer {
    fn drop(&mut self) {
        unsafe {
            HeapFree(GetProcessHeap(), 0, self.address.cast());
        }
    }
}
