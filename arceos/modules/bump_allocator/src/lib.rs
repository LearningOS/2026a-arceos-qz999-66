#![no_std]

use allocator::{AllocError, AllocResult, BaseAllocator, ByteAllocator, PageAllocator};
use core::alloc::Layout;
use core::ptr::NonNull;

#[inline]
const fn align_down(pos: usize, align: usize) -> usize {
    pos & !(align - 1)
}

#[inline]
const fn align_up(pos: usize, align: usize) -> usize {
    (pos + align - 1) & !(align - 1)
}

/// Early memory allocator
/// Use it before formal bytes-allocator and pages-allocator can work!
/// This is a double-end memory range:
/// - Alloc bytes forward
/// - Alloc pages backward
///
/// [ bytes-used | avail-area | pages-used ]
/// |            | -->    <-- |            |
/// start       b_pos        p_pos       end
///
/// For bytes area, 'count' records number of allocations.
/// When it goes down to ZERO, free bytes-used area.
/// For pages area, it will never be freed!
///
pub struct EarlyAllocator<const SIZE: usize> {
    start: usize,
    end: usize,
    b_pos: usize,
    p_pos: usize,
    b_count: usize,
}

impl<const SIZE: usize> EarlyAllocator<SIZE> {
    pub const fn new() -> Self {
        Self {
            start: 0,
            end: 0,
            b_pos: 0,
            p_pos: 0,
            b_count: 0,
        }
    }

    /// Aligns a memory region to page boundaries and returns its usable range.
    fn aligned_region(start: usize, size: usize) -> AllocResult<(usize, usize)> {
        let start = align_up(start, SIZE);
        let end = start
            .checked_add(size)
            .map(|end| align_down(end, SIZE))
            .ok_or(AllocError::InvalidParam)?;
        if end <= start {
            return Err(AllocError::InvalidParam);
        }
        Ok((start, end))
    }
}

impl<const SIZE: usize> Default for EarlyAllocator<SIZE> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const SIZE: usize> BaseAllocator for EarlyAllocator<SIZE> {
    fn init(&mut self, start: usize, size: usize) {
        if let Ok((start, end)) = Self::aligned_region(start, size) {
            self.start = start;
            self.end = end;
            self.b_pos = start;
            self.p_pos = end;
        } else {
            self.start = 0;
            self.end = 0;
            self.b_pos = 0;
            self.p_pos = 0;
        }
        self.b_count = 0;
    }

    fn add_memory(&mut self, start: usize, size: usize) -> AllocResult {
        if size == 0 {
            return Ok(());
        }
        let (start, end) = Self::aligned_region(start, size)?;

        if self.end == 0 {
            // Not initialized yet.
            self.start = start;
            self.end = end;
            self.b_pos = start;
            self.p_pos = end;
            return Ok(());
        }

        if start < self.end {
            return Err(AllocError::MemoryOverlap);
        }
        if start > self.end {
            // Discrete regions cannot be represented by a single bump range.
            return Err(AllocError::InvalidParam);
        }

        self.end = end;
        Ok(())
    }
}

impl<const SIZE: usize> ByteAllocator for EarlyAllocator<SIZE> {
    fn alloc(&mut self, layout: Layout) -> AllocResult<NonNull<u8>> {
        if layout.size() == 0 {
            return NonNull::new(align_up(self.b_pos, layout.align()) as *mut u8)
                .ok_or(AllocError::NoMemory);
        }

        let start = align_up(self.b_pos, layout.align());
        let end = start
            .checked_add(layout.size())
            .ok_or(AllocError::NoMemory)?;
        if end > self.p_pos {
            return Err(AllocError::NoMemory);
        }

        self.b_pos = end;
        self.b_count += 1;
        NonNull::new(start as *mut u8).ok_or(AllocError::NoMemory)
    }

    fn dealloc(&mut self, _pos: NonNull<u8>, _layout: Layout) {
        if self.b_count == 0 {
            return;
        }
        self.b_count -= 1;
        if self.b_count == 0 {
            // All byte allocations are freed, reclaim the whole byte area.
            self.b_pos = self.start;
        }
    }

    fn total_bytes(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    fn used_bytes(&self) -> usize {
        self.b_pos.saturating_sub(self.start) + self.end.saturating_sub(self.p_pos)
    }

    fn available_bytes(&self) -> usize {
        self.p_pos.saturating_sub(self.b_pos)
    }
}

impl<const SIZE: usize> PageAllocator for EarlyAllocator<SIZE> {
    const PAGE_SIZE: usize = SIZE;

    fn alloc_pages(&mut self, num_pages: usize, align_pow2: usize) -> AllocResult<usize> {
        let size = num_pages
            .checked_mul(SIZE)
            .ok_or(AllocError::InvalidParam)?;
        let align = align_pow2.max(SIZE);
        if !align.is_power_of_two() {
            return Err(AllocError::InvalidParam);
        }

        let start = align_down(
            self.p_pos.checked_sub(size).ok_or(AllocError::NoMemory)?,
            align,
        );
        if start < self.b_pos {
            return Err(AllocError::NoMemory);
        }

        self.p_pos = start;
        Ok(start)
    }

    fn dealloc_pages(&mut self, _pos: usize, _num_pages: usize) {
        // Pages are never freed for the early allocator.
    }

    fn total_pages(&self) -> usize {
        self.total_bytes() / SIZE
    }

    fn used_pages(&self) -> usize {
        self.end.saturating_sub(self.p_pos) / SIZE
    }

    fn available_pages(&self) -> usize {
        self.p_pos.saturating_sub(self.b_pos) / SIZE
    }
}
