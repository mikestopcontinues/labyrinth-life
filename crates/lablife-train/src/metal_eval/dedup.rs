use super::pack::RULE_K_PAD;

#[inline]
fn hash_rule_f16(rule: &[u16]) -> u64 {
    debug_assert_eq!(rule.len(), RULE_K_PAD);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in rule.as_chunks::<4>().0 {
        let word = u64::from(chunk[0])
            | (u64::from(chunk[1]) << 16)
            | (u64::from(chunk[2]) << 32)
            | (u64::from(chunk[3]) << 48);
        h = (h ^ word).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 33;
    h | 1
}

/// Stack-resident zero-allocation rule deduplicator for a single Metal batch.
/// Guarantees `u_count <= b <= METAL_MAX_B` and exact 128-byte equality (collision-proof!).
pub(super) struct BatchRuleDedup {
    rules_dst: *mut u16,
    pub(super) u_count: usize,
    last_uid: u32,
    table: [(u64, u32); 256],
}

impl BatchRuleDedup {
    #[inline]
    pub(super) fn new(rules_dst: *mut u16) -> Self {
        Self {
            rules_dst,
            u_count: 0,
            last_uid: 0,
            table: [(0, u32::MAX); 256],
        }
    }

    #[inline]
    pub(super) unsafe fn intern(&mut self, rule: &[u16]) -> u32 {
        debug_assert_eq!(rule.len(), RULE_K_PAD);
        if self.u_count > 0 {
            // SAFETY: `last_uid < u_count <= METAL_MAX_B` and `rules_dst` holds `METAL_MAX_B * RULE_K_PAD`.
            let prev = unsafe {
                std::slice::from_raw_parts(
                    self.rules_dst.add(self.last_uid as usize * RULE_K_PAD),
                    RULE_K_PAD,
                )
            };
            if prev == rule {
                return self.last_uid;
            }
        }
        let h = hash_rule_f16(rule);
        let base = (h as usize) & 255;
        let mut empty_slot: Option<usize> = None;
        for probe in 0..8 {
            let idx = (base + probe) & 255;
            let (sh, suid) = self.table[idx];
            if suid == u32::MAX {
                empty_slot = Some(idx);
                break;
            }
            if sh == h {
                // SAFETY: `suid < u_count <= METAL_MAX_B`.
                let existing = unsafe {
                    std::slice::from_raw_parts(
                        self.rules_dst.add(suid as usize * RULE_K_PAD),
                        RULE_K_PAD,
                    )
                };
                if existing == rule {
                    self.last_uid = suid;
                    return suid;
                }
            }
        }
        let uid = self.u_count as u32;
        // SAFETY: `u_count < b <= METAL_MAX_B`.
        unsafe {
            std::ptr::copy_nonoverlapping(
                rule.as_ptr(),
                self.rules_dst.add(self.u_count * RULE_K_PAD),
                RULE_K_PAD,
            );
        }
        self.u_count += 1;
        if let Some(slot_idx) = empty_slot {
            self.table[slot_idx] = (h, uid);
        }
        self.last_uid = uid;
        uid
    }
}
