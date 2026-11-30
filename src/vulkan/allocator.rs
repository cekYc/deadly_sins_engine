#[derive(Clone, Copy, Debug)]
pub struct ChunkAllocation {
    pub vertex_offset: u32,
    pub index_offset: u32,
    pub vertex_count: u32,
    pub opaque_index_count: u32,
    pub transparent_index_count: u32,
    // Size fields in bytes for freeing
    pub vertex_size_bytes: u32,
    pub index_size_bytes: u32,
}

#[derive(Clone, Debug)]
pub struct FreeBlock {
    pub offset: u32,
    pub size: u32,
}

pub struct MegabufferAllocator {
    pub capacity: u32,
    pub free_blocks: Vec<FreeBlock>,
}

impl MegabufferAllocator {
    pub fn new(capacity: u32) -> Self {
        Self {
            capacity,
            free_blocks: vec![FreeBlock { offset: 0, size: capacity }],
        }
    }

    pub fn allocate(&mut self, size: u32) -> Option<u32> {
        if size == 0 {
            return Some(0);
        }

        // Align size to 4 bytes
        let size = (size + 3) & !3;

        let mut best_idx = None;
        for (i, block) in self.free_blocks.iter().enumerate() {
            if block.size >= size {
                best_idx = Some(i);
                break; // First fit is enough
            }
        }

        if let Some(idx) = best_idx {
            let block = &mut self.free_blocks[idx];
            let offset = block.offset;
            block.offset += size;
            block.size -= size;
            if block.size == 0 {
                self.free_blocks.remove(idx);
            }
            Some(offset)
        } else {
            None
        }
    }

    /// Şu anda tahsisli bayt sayısı.
    pub fn used_bytes(&self) -> u64 {
        let free: u64 = self.free_blocks.iter().map(|b| b.size as u64).sum();
        (self.capacity as u64).saturating_sub(free)
    }

    pub fn reset(&mut self) {
        self.free_blocks.clear();
        self.free_blocks.push(FreeBlock { offset: 0, size: self.capacity });
    }

    pub fn free(&mut self, offset: u32, mut size: u32) {
        if size == 0 {
            return;
        }
        size = (size + 3) & !3;

        self.free_blocks.push(FreeBlock { offset, size });
        
        // Sort and compact
        self.free_blocks.sort_by_key(|b| b.offset);
        let mut i = 0;
        while i < self.free_blocks.len() - 1 {
            if self.free_blocks[i].offset + self.free_blocks[i].size == self.free_blocks[i + 1].offset {
                self.free_blocks[i].size += self.free_blocks[i + 1].size;
                self.free_blocks.remove(i + 1);
            } else {
                i += 1;
            }
        }
    }
}
