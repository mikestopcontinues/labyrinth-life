use super::protocol::PackedF16Slab;
use crate::metal_eval::{METAL_MAX_B, METAL_MAX_T};
use std::collections::VecDeque;
use std::rc::Rc;

pub(super) const METAL_DISPATCH_MAX_B: usize = 2048;
pub(super) const METAL_DISPATCH_MAX_T: usize = 65_536;
pub(super) const METAL_IMMEDIATE_B: usize = 1024;
/// Matches `LARGE_M_GEMM_THRESH = 512` in `metal_eval/encode_slot.rs` so overlapped launches
/// stay on the fast `64x64` GEMM path while starting sooner than `768`.
pub(super) const METAL_OVERLAP_MIN_B: usize = 512;
pub(super) const METAL_COALESCE_US: u64 = 650;

struct QueuedF16Slab {
    sub_id: usize,
    cursor: usize,
    slab: Rc<PackedF16Slab>,
}

pub(super) struct DispatchedSlabSlice {
    pub(super) sub_id: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) slab: Rc<PackedF16Slab>,
}

pub(super) struct SlabRoute {
    pub(super) sub_id: usize,
    pub(super) start: usize,
    pub(super) count: usize,
}

/// Invariant-preserving queue of worker-packed FP16 slabs: tracks `total_leaves` atomically with
/// every push/pop so callers can never confuse slab count with leaf count.
pub(super) struct F16SlabQueue {
    slabs: VecDeque<QueuedF16Slab>,
    total_leaves: usize,
}

impl F16SlabQueue {
    pub(super) fn with_capacity(cap: usize) -> Self {
        Self {
            slabs: VecDeque::with_capacity(cap),
            total_leaves: 0,
        }
    }

    #[inline]
    pub(super) fn total_leaves(&self) -> usize {
        self.total_leaves
    }

    #[inline]
    pub(super) fn is_empty(&self) -> bool {
        self.total_leaves == 0
    }

    pub(super) fn push(&mut self, sub_id: usize, slab: PackedF16Slab) {
        let len = slab.len();
        if len == 0 {
            return;
        }
        self.total_leaves += len;
        self.slabs.push_back(QueuedF16Slab {
            sub_id,
            cursor: 0,
            slab: Rc::new(slab),
        });
    }

    pub(super) fn pop_batch_into(&mut self, out: &mut Vec<DispatchedSlabSlice>) {
        out.clear();
        let max_b = METAL_DISPATCH_MAX_B.min(METAL_MAX_B);
        let max_t = METAL_DISPATCH_MAX_T.min(METAL_MAX_T);
        let mut b_acc = 0usize;
        let mut t_acc = 0usize;

        while b_acc < max_b {
            let Some(front) = self.slabs.front_mut() else {
                break;
            };
            let slab_len = front.slab.len();
            let start = front.cursor;
            let b_rem = max_b - b_acc;
            let mut take = 0usize;
            let mut t_take = 0usize;
            while take < b_rem && start + take < slab_len {
                let k = usize::from(front.slab.tok_lens[start + take]);
                if (b_acc > 0 || take > 0) && t_acc + t_take + k > max_t {
                    break;
                }
                t_take += k;
                take += 1;
            }
            if take == 0 {
                break;
            }
            let end = start + take;
            self.total_leaves -= take;
            b_acc += take;
            t_acc += t_take;
            if end == slab_len {
                if let Some(full) = self.slabs.pop_front() {
                    out.push(DispatchedSlabSlice {
                        sub_id: full.sub_id,
                        start,
                        end,
                        slab: full.slab,
                    });
                }
            } else {
                let sub_id = front.sub_id;
                let slab = Rc::clone(&front.slab);
                front.cursor = end;
                out.push(DispatchedSlabSlice {
                    sub_id,
                    start,
                    end,
                    slab,
                });
                break;
            }
        }
    }
}
