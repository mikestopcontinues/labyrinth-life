use super::buffers::{
    METAL_NUM_SLOTS, MetalF16SlabSlice, MetalFlatOutputs, MetalInFlight, MetalLeafInput,
};
use super::dedup::BatchRuleDedup;
use super::engine_init::MetalFastNetEngine;
use super::pack::{
    ACT_K_PAD, METAL_MAX_B, METAL_MAX_T, RULE_K_PAD, STATE_K_PAD, pack_f32_to_f16_sat_padded,
};
use anyhow::{Result, bail};
use lablife_ai::encoder::{MAX_CANDIDATE_ACTIONS, MAX_PLAYERS};
use objc2::rc::autoreleasepool;
use objc2_metal::{MTLBuffer, MTLCommandBuffer};
use std::sync::Arc;
use std::sync::atomic::Ordering;

impl MetalFastNetEngine {
    /// Returns the first non-busy ring slot starting at `hint`, or `None` if all
    /// `METAL_NUM_SLOTS` slots are currently in flight.
    #[must_use]
    pub fn next_free_slot(&self, hint: usize) -> Option<usize> {
        let start = hint % METAL_NUM_SLOTS;
        for off in 0..METAL_NUM_SLOTS {
            let idx = (start + off) % METAL_NUM_SLOTS;
            if !self.slot_busy[idx].load(Ordering::Acquire) {
                return Some(idx);
            }
        }
        None
    }

    /// Bulk-copies worker-prepacked FP16 slabs into `slots[slot_idx]` and commits ONE asynchronous
    /// concurrent Metal command buffer. Zero per-leaf `f32 -> f16` conversion on the Metal thread
    /// and zero GPU `prep_*` kernel launches!
    pub fn submit_slot_f16_slabs(
        &self,
        slot_idx: usize,
        slices: &[MetalF16SlabSlice<'_>],
    ) -> Result<MetalInFlight> {
        assert!(
            slot_idx < METAL_NUM_SLOTS,
            "invalid Metal slot_idx {slot_idx}"
        );
        let mut b = 0usize;
        let mut total_tokens = 0usize;
        for s in slices {
            let sb = s.tok_lens.len();
            assert_eq!(
                s.player_counts.len(),
                sb,
                "MetalF16SlabSlice player_counts len mismatch"
            );
            assert_eq!(
                s.states_f16.len(),
                sb * STATE_K_PAD,
                "MetalF16SlabSlice states_f16 len mismatch"
            );
            let mut st = 0usize;
            for &k in s.tok_lens {
                let ku = usize::from(k);
                assert!(
                    ku <= MAX_CANDIDATE_ACTIONS,
                    "action count {ku} > MAX_CANDIDATE_ACTIONS"
                );
                st += ku;
            }
            assert_eq!(
                s.actions_f16.len(),
                st * ACT_K_PAD,
                "MetalF16SlabSlice actions_f16 len mismatch"
            );
            b += sb;
            total_tokens += st;
        }
        assert!(b > 0 && b <= METAL_MAX_B, "Metal batch B={b} out of bounds");
        assert!(
            total_tokens <= METAL_MAX_T,
            "packed tokens {total_tokens} > METAL_MAX_T ({METAL_MAX_T})"
        );
        assert!(
            self.slot_busy[slot_idx]
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
            "Metal slot {slot_idx} is already in flight!"
        );

        let slot = &self.slots[slot_idx];
        let mut tok_lens = Vec::with_capacity(b);
        let u_rules: usize;

        // SAFETY: `slot_busy[slot_idx]` is exclusively owned by this call until `finish_slot`
        // (or `MetalInFlight::drop` after `waitUntilCompleted`), and all slice lengths & totals
        // are pre-validated above against `METAL_MAX_B` and `METAL_MAX_T`.
        unsafe {
            let states_dst = slot.states_f16.contents().as_ptr().cast::<u16>();
            let rules_dst = slot.rule_in_f16.contents().as_ptr().cast::<u16>();
            let rule_owner_dst = slot.rule_owner_u32.contents().as_ptr().cast::<u32>();
            let actions_dst = slot.actions_f16.contents().as_ptr().cast::<u16>();
            let tok_off_dst = slot.tok_offset_u32.contents().as_ptr().cast::<u32>();
            let tok_len_dst = slot.tok_len_u32.contents().as_ptr().cast::<u32>();
            let tok_owner_dst = slot.tok_owner_u32.contents().as_ptr().cast::<u32>();
            let pc_dst = slot.player_counts_u32.contents().as_ptr().cast::<u32>();

            let mut dedup = BatchRuleDedup::new(rules_dst);
            let mut bi = 0usize;
            let mut t_cur = 0usize;
            for s in slices {
                let sb = s.tok_lens.len();
                if sb == 0 {
                    continue;
                }
                std::ptr::copy_nonoverlapping(
                    s.states_f16.as_ptr(),
                    states_dst.add(bi * STATE_K_PAD),
                    s.states_f16.len(),
                );
                if !s.actions_f16.is_empty() {
                    std::ptr::copy_nonoverlapping(
                        s.actions_f16.as_ptr(),
                        actions_dst.add(t_cur * ACT_K_PAD),
                        s.actions_f16.len(),
                    );
                }
                for (local_i, (&k_u16, &pc_u8)) in
                    s.tok_lens.iter().zip(s.player_counts.iter()).enumerate()
                {
                    let rule_slice =
                        &s.states_f16[local_i * STATE_K_PAD..local_i * STATE_K_PAD + RULE_K_PAD];
                    *rule_owner_dst.add(bi) = dedup.intern(rule_slice);
                    let k = usize::from(k_u16);
                    *tok_off_dst.add(bi) = t_cur as u32;
                    *tok_len_dst.add(bi) = k as u32;
                    *pc_dst.add(bi) = usize::from(pc_u8).clamp(1, MAX_PLAYERS) as u32;
                    if k > 0 {
                        std::slice::from_raw_parts_mut(tok_owner_dst.add(t_cur), k).fill(bi as u32);
                        t_cur += k;
                    }
                    tok_lens.push(k);
                    bi += 1;
                }
            }
            u_rules = dedup.u_count;
            debug_assert_eq!(bi, b);
            debug_assert_eq!(t_cur, total_tokens);
        }

        let res = self.encode_and_commit_slot(slot_idx, b, u_rules, total_tokens, tok_lens);
        if res.is_err() {
            self.slot_busy[slot_idx].store(false, Ordering::Release);
        }
        res
    }

    /// Packs `f32` `items` into `slots[slot_idx]` via NEON saturating FP16 conversion and commits
    /// ONE asynchronous concurrent Metal command buffer using the exact same GPU graph as
    /// `submit_slot_f16_slabs`.
    pub fn submit_slot(
        &self,
        slot_idx: usize,
        items: &[MetalLeafInput<'_>],
    ) -> Result<MetalInFlight> {
        assert!(
            slot_idx < METAL_NUM_SLOTS,
            "invalid Metal slot_idx {slot_idx}"
        );
        let b = items.len();
        assert!(b > 0 && b <= METAL_MAX_B, "Metal batch B={b} out of bounds");
        let total_tokens: usize = items.iter().map(|it| it.actions.len()).sum();
        assert!(
            total_tokens <= METAL_MAX_T,
            "packed tokens {total_tokens} > METAL_MAX_T ({METAL_MAX_T})"
        );
        for it in items {
            assert!(
                it.actions.len() <= MAX_CANDIDATE_ACTIONS,
                "action count {} > MAX_CANDIDATE_ACTIONS",
                it.actions.len()
            );
        }
        assert!(
            self.slot_busy[slot_idx]
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
            "Metal slot {slot_idx} is already in flight!"
        );

        let slot = &self.slots[slot_idx];
        let mut tok_lens = Vec::with_capacity(b);
        let mut t_total = 0usize;
        let u_rules: usize;

        // SAFETY: `slot_busy[slot_idx]` is exclusively owned by this call until `finish_slot`
        // (or `MetalInFlight::drop` after `waitUntilCompleted`), and all bounds are pre-checked.
        unsafe {
            let states_dst = slot.states_f16.contents().as_ptr().cast::<u16>();
            let rules_dst = slot.rule_in_f16.contents().as_ptr().cast::<u16>();
            let rule_owner_dst = slot.rule_owner_u32.contents().as_ptr().cast::<u32>();
            let actions_dst = slot.actions_f16.contents().as_ptr().cast::<u16>();
            let tok_off_dst = slot.tok_offset_u32.contents().as_ptr().cast::<u32>();
            let tok_len_dst = slot.tok_len_u32.contents().as_ptr().cast::<u32>();
            let tok_owner_dst = slot.tok_owner_u32.contents().as_ptr().cast::<u32>();
            let pc_dst = slot.player_counts_u32.contents().as_ptr().cast::<u32>();

            let mut dedup = BatchRuleDedup::new(rules_dst);
            for (bi, item) in items.iter().enumerate() {
                let s_row =
                    std::slice::from_raw_parts_mut(states_dst.add(bi * STATE_K_PAD), STATE_K_PAD);
                pack_f32_to_f16_sat_padded(item.state, s_row);
                *rule_owner_dst.add(bi) = dedup.intern(&s_row[..RULE_K_PAD]);

                let k = item.actions.len();
                *tok_off_dst.add(bi) = t_total as u32;
                *tok_len_dst.add(bi) = k as u32;
                *pc_dst.add(bi) = item.player_count.clamp(1, MAX_PLAYERS) as u32;
                if k > 0 {
                    for (j, act) in item.actions.iter().enumerate() {
                        let a_row = std::slice::from_raw_parts_mut(
                            actions_dst.add((t_total + j) * ACT_K_PAD),
                            ACT_K_PAD,
                        );
                        pack_f32_to_f16_sat_padded(act, a_row);
                    }
                    std::slice::from_raw_parts_mut(tok_owner_dst.add(t_total), k).fill(bi as u32);
                    t_total += k;
                }
                tok_lens.push(k);
            }
            u_rules = dedup.u_count;
        }

        let res = self.encode_and_commit_slot(slot_idx, b, u_rules, t_total, tok_lens);
        if res.is_err() {
            self.slot_busy[slot_idx].store(false, Ordering::Release);
        }
        res
    }

    /// Waits for `in_flight` and invokes `on_ready(v_probs_f32, logits_f32, tok_lens)` directly on
    /// Metal unified shared memory before releasing the slot — avoiding intermediate full-batch
    /// `Vec` allocations and double `memcpy` on the single Metal server thread.
    pub fn finish_slot_with_slices<R>(
        &self,
        in_flight: MetalInFlight,
        on_ready: impl FnOnce(&[f32], &[f32], &[usize]) -> R,
    ) -> Result<R> {
        assert!(
            Arc::ptr_eq(&self.slot_busy, &in_flight.slot_busy),
            "MetalInFlight belongs to a different MetalFastNetEngine instance"
        );
        autoreleasepool(|_| {
            let mut in_flight = in_flight;
            in_flight.cmd_buf.waitUntilCompleted();
            let err_opt = in_flight.cmd_buf.error();
            let slot_idx = in_flight.slot_idx;
            let b_count = in_flight.b_count;
            let t_count = in_flight.t_count;

            if let Some(err) = err_opt {
                in_flight.completed = true;
                self.slot_busy[slot_idx].store(false, Ordering::Release);
                drop(in_flight);
                bail!("Metal FP16 command buffer failed: {err:?}");
            }

            let slot = &self.slots[slot_idx];
            // SAFETY: `waitUntilCompleted` guarantees GPU writes to `v_probs_out_f32` and
            // `logits_out_f32` are globally visible on CPU unified memory while `slot_busy[slot_idx]`
            // is still held; `on_ready` only borrows slices before the slot is released below.
            let res = unsafe {
                let v_slice = std::slice::from_raw_parts(
                    slot.v_probs_out_f32.contents().as_ptr().cast::<f32>(),
                    b_count * MAX_PLAYERS,
                );
                let l_slice = std::slice::from_raw_parts(
                    slot.logits_out_f32.contents().as_ptr().cast::<f32>(),
                    t_count,
                );
                on_ready(v_slice, l_slice, &in_flight.tok_lens)
            };
            in_flight.completed = true;
            self.slot_busy[slot_idx].store(false, Ordering::Release);
            // Explicitly drop `MetalInFlight` (and its Objective-C `MTLCommandBuffer`) inside the
            // active autorelease pool so any internal Metal teardown objects drain immediately.
            drop(in_flight);
            Ok(res)
        })
    }

    /// Waits for `in_flight` and reads zero-fragmentation flat unified-memory outputs (`1` `Vec<f32>`
    /// bulk copy instead of `B` per-leaf heap allocations on the Metal server thread!).
    pub fn finish_slot_flat(&self, in_flight: MetalInFlight) -> Result<MetalFlatOutputs> {
        self.finish_slot_with_slices(in_flight, |v_slice, l_slice, tok_lens_usize| {
            let b_count = tok_lens_usize.len();
            let mut v_probs = Vec::with_capacity(b_count);
            for bi in 0..b_count {
                let mut vp = [0.0f32; MAX_PLAYERS];
                vp.copy_from_slice(&v_slice[bi * MAX_PLAYERS..(bi + 1) * MAX_PLAYERS]);
                v_probs.push(vp);
            }
            let logits_flat = l_slice.to_vec();
            let tok_lens: Vec<u16> = tok_lens_usize.iter().map(|&k| k as u16).collect();
            MetalFlatOutputs {
                v_probs,
                logits_flat,
                tok_lens,
            }
        })
    }

    /// Waits for `in_flight` to finish on GPU and reads zero-copy `f32` outputs from unified memory.
    /// Consumes `MetalInFlight` by value to enforce single-completion ownership of the slot!
    pub fn finish_slot(
        &self,
        in_flight: MetalInFlight,
    ) -> Result<Vec<([f32; MAX_PLAYERS], Vec<f32>)>> {
        let flat = self.finish_slot_flat(in_flight)?;
        let mut out = Vec::with_capacity(flat.v_probs.len());
        let mut offset = 0usize;
        for (vp, k_u16) in flat.v_probs.into_iter().zip(flat.tok_lens) {
            let k = usize::from(k_u16);
            let logits = if k > 0 {
                let v = flat.logits_flat[offset..offset + k].to_vec();
                offset += k;
                v
            } else {
                Vec::new()
            };
            out.push((vp, logits));
        }
        Ok(out)
    }

    /// Synchronous batch helper that automatically chunks arbitrary inputs by `(METAL_MAX_B, METAL_MAX_T)`.
    pub fn eval_batch(
        &self,
        items: &[MetalLeafInput<'_>],
    ) -> Result<Vec<([f32; MAX_PLAYERS], Vec<f32>)>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(items.len());
        let mut pos = 0usize;
        while pos < items.len() {
            let mut end = pos;
            let mut tok = 0usize;
            while end < items.len() && (end - pos) < METAL_MAX_B {
                let k = items[end].actions.len();
                if end > pos && tok + k > METAL_MAX_T {
                    break;
                }
                tok += k;
                end += 1;
            }
            let inflight = self.submit_slot(0, &items[pos..end])?;
            out.extend(self.finish_slot(inflight)?);
            pos = end;
        }
        Ok(out)
    }
}
