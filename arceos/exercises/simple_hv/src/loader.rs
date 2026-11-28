use std::fs::File;
use std::io::{self, Read};

use alloc::vec;
use axhal::mem::{VirtAddr, PAGE_SIZE_4K};
use axhal::paging::MappingFlags;
use axmm::AddrSpace;

use crate::VM_ENTRY;

/// Loads the guest kernel image into the VM's address space.
///
/// The image is a raw binary produced by `rust-objcopy`, so it is copied
/// verbatim to `VM_ENTRY`. The guest also reads a magic word from guest
/// physical address `0x40`; that low page is mapped and populated here.
pub fn load_vm_image(fname: &str, uspace: &mut AddrSpace) -> io::Result<()> {
    let mut file = File::open(fname)?;
    let size = file.metadata()?.len() as usize;
    if size == 0 {
        return Err(io::Error::InvalidInput);
    }

    let pages = (size + PAGE_SIZE_4K - 1) / PAGE_SIZE_4K;
    let map_size = pages * PAGE_SIZE_4K;
    uspace
        .map_alloc(
            VirtAddr::from(VM_ENTRY),
            map_size,
            MappingFlags::READ | MappingFlags::WRITE | MappingFlags::EXECUTE | MappingFlags::USER,
            true,
        )
        .map_err(|_| io::Error::NoMemory)?;

    let mut buf = vec![0u8; size];
    file.read_exact(&mut buf)?;
    uspace
        .write(VirtAddr::from(VM_ENTRY), &buf)
        .map_err(|_| io::Error::BadAddress)?;

    // The guest reads a magic value from GPA 0x40 with `ld a0, 64(zero)`.
    uspace
        .map_alloc(
            VirtAddr::from(0usize),
            PAGE_SIZE_4K,
            MappingFlags::READ | MappingFlags::WRITE | MappingFlags::USER,
            true,
        )
        .map_err(|_| io::Error::NoMemory)?;
    uspace
        .write(VirtAddr::from(0x40usize), &0x6688u64.to_le_bytes())
        .map_err(|_| io::Error::BadAddress)?;

    ax_println!("Loaded VM image: {} ({} bytes)", fname, size);
    Ok(())
}
