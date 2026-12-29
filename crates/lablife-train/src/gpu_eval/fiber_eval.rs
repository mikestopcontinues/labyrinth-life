use super::protocol::{
    LeafItem, NUM_K_BUCKETS, ReplyPayload, ServerMsg, WorkerReply, WorkerSubmission, k_bucket_index,
};
#[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
use super::protocol::{PackedF16Slab, WorkerPackedF16Submission};
use core::cell::RefCell;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use lablife_ai::encoder::{ACTION_DIM, MAX_PLAYERS, STATE_DIM};
use lablife_ai::mcts::{AsyncLeafEvaluator, EvalOutput};
use lablife_nn::softmax_from_logits;
use std::rc::Rc;
use std::sync::mpsc;

// ================================================================================================
// Single-threaded per-worker decoupled event-driven cooperative fiber pool (zero locks, zero tokio!)
// ================================================================================================

pub(super) const WORKER_FLUSH_CHUNK: usize = 128;

pub(super) struct PendingLeafRef {
    pub(super) fiber_slot: usize,
    pub(super) leaf_idx: usize,
}

struct FiberEvalSlot {
    remaining: usize,
    results: Vec<Option<EvalOutput>>,
}

pub(super) struct BankCollector {
    pub(super) current_slot: usize,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    unified_packed: bool,
    num_models: usize,
    pending_items: Vec<[Vec<LeafItem>; NUM_K_BUCKETS]>,
    pending_refs: Vec<[Vec<PendingLeafRef>; NUM_K_BUCKETS]>,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pending_slabs: Vec<PackedF16Slab>,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pending_slab_refs: Vec<Vec<PendingLeafRef>>,
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    pub(super) recycled_slabs: Vec<PackedF16Slab>,
    fiber_slots: Vec<Option<FiberEvalSlot>>,
    ready_outputs: Vec<Option<Vec<EvalOutput>>>,
}

impl BankCollector {
    pub(super) fn new(num_slots: usize, unified_packed: bool, num_models: usize) -> Self {
        let nm = num_models.max(1);
        Self {
            current_slot: 0,
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            unified_packed,
            num_models: nm,
            pending_items: if unified_packed {
                Vec::new()
            } else {
                (0..nm)
                    .map(|_| [Vec::with_capacity(256), Vec::with_capacity(256)])
                    .collect()
            },
            pending_refs: if unified_packed {
                Vec::new()
            } else {
                (0..nm)
                    .map(|_| [Vec::with_capacity(256), Vec::with_capacity(256)])
                    .collect()
            },
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            pending_slabs: if unified_packed {
                (0..nm)
                    .map(|m| {
                        let cap = if m == 0 { WORKER_FLUSH_CHUNK } else { 32 };
                        PackedF16Slab::with_capacity(cap, cap * 32)
                    })
                    .collect()
            } else {
                Vec::new()
            },
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            pending_slab_refs: if unified_packed {
                (0..nm)
                    .map(|m| Vec::with_capacity(if m == 0 { WORKER_FLUSH_CHUNK } else { 32 }))
                    .collect()
            } else {
                Vec::new()
            },
            #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
            recycled_slabs: Vec::with_capacity(4),
            fiber_slots: (0..num_slots).map(|_| None).collect(),
            ready_outputs: (0..num_slots).map(|_| None).collect(),
        }
    }

    #[inline]
    pub(super) fn pending_len(&self) -> usize {
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
        if self.unified_packed {
            return self.pending_slabs.iter().map(PackedF16Slab::len).sum();
        }
        self.pending_items
            .iter()
            .map(|per_m| per_m[0].len() + per_m[1].len())
            .sum()
    }
}

#[derive(Clone)]
pub struct LocalBankEval {
    collector: Rc<RefCell<BankCollector>>,
    model_id: u8,
}

impl LocalBankEval {
    pub(super) fn new(collector: Rc<RefCell<BankCollector>>) -> Self {
        Self {
            collector,
            model_id: 0,
        }
    }

    #[must_use]
    pub fn with_model(&self, model_id: usize) -> Self {
        let nm = self.collector.borrow().num_models;
        assert!(
            model_id < nm,
            "LocalBankEval::with_model({model_id}) out of range (num_models={nm})"
        );
        Self {
            collector: Rc::clone(&self.collector),
            model_id: model_id as u8,
        }
    }
}

enum PendingEvalInput {
    Empty,
    Items(Vec<LeafItem>),
    Owned {
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    },
}

struct BankEvalFuture {
    collector: Rc<RefCell<BankCollector>>,
    model_id: u8,
    parked_slot: Option<usize>,
    pending_input: PendingEvalInput,
}

impl Unpin for BankEvalFuture {}

impl Future for BankEvalFuture {
    type Output = Vec<EvalOutput>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut col = this.collector.borrow_mut();
        if let Some(slot) = this.parked_slot {
            if let Some(out) = col.ready_outputs[slot].take() {
                this.parked_slot = None;
                return Poll::Ready(out);
            }
            return Poll::Pending;
        }
        let input = std::mem::replace(&mut this.pending_input, PendingEvalInput::Empty);
        let count = match &input {
            PendingEvalInput::Empty => 0,
            PendingEvalInput::Items(items) => items.len(),
            PendingEvalInput::Owned { states, .. } => states.len(),
        };
        if count == 0 {
            return Poll::Ready(Vec::new());
        }
        let slot = col.current_slot;
        col.fiber_slots[slot] = Some(FiberEvalSlot {
            remaining: count,
            results: (0..count).map(|_| None).collect(),
        });
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
        if col.unified_packed {
            let m_idx = usize::from(this.model_id);
            match input {
                PendingEvalInput::Empty => {}
                PendingEvalInput::Items(items) => {
                    for (leaf_idx, item) in items.iter().enumerate() {
                        col.pending_slabs[m_idx].push_leaf(
                            &item.state,
                            &item.actions,
                            item.player_count,
                        );
                        col.pending_slab_refs[m_idx].push(PendingLeafRef {
                            fiber_slot: slot,
                            leaf_idx,
                        });
                    }
                }
                PendingEvalInput::Owned {
                    states,
                    actions,
                    player_count,
                } => {
                    for (leaf_idx, (state, acts)) in states.iter().zip(actions.iter()).enumerate() {
                        col.pending_slabs[m_idx].push_leaf(state, acts, player_count);
                        col.pending_slab_refs[m_idx].push(PendingLeafRef {
                            fiber_slot: slot,
                            leaf_idx,
                        });
                    }
                }
            }
            this.parked_slot = Some(slot);
            return Poll::Pending;
        }
        let m_idx = usize::from(this.model_id).min(col.pending_items.len().saturating_sub(1));
        let items: Vec<LeafItem> = match input {
            PendingEvalInput::Empty => Vec::new(),
            PendingEvalInput::Items(items) => items,
            PendingEvalInput::Owned {
                states,
                actions,
                player_count,
            } => states
                .into_iter()
                .zip(actions)
                .map(|(state, actions)| LeafItem {
                    state,
                    actions,
                    player_count,
                })
                .collect(),
        };
        for (leaf_idx, item) in items.into_iter().enumerate() {
            let kb = k_bucket_index(item.actions.len());
            col.pending_items[m_idx][kb].push(item);
            col.pending_refs[m_idx][kb].push(PendingLeafRef {
                fiber_slot: slot,
                leaf_idx,
            });
        }
        this.parked_slot = Some(slot);
        Poll::Pending
    }
}

impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for LocalBankEval {
    type Output = EvalOutput;

    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + 'a {
        assert_eq!(
            states.len(),
            actions.len(),
            "LocalBankEval::eval_batch states/actions length mismatch"
        );
        let items: Vec<LeafItem> = states
            .iter()
            .zip(actions.iter())
            .map(|(s, a)| LeafItem {
                state: *s,
                actions: a.to_vec(),
                player_count,
            })
            .collect();
        BankEvalFuture {
            collector: Rc::clone(&self.collector),
            model_id: self.model_id,
            parked_slot: None,
            pending_input: PendingEvalInput::Items(items),
        }
    }

    fn eval_batch_owned(
        &self,
        states: Vec<[f32; STATE_DIM]>,
        actions: Vec<Vec<[f32; ACTION_DIM]>>,
        player_count: usize,
    ) -> impl Future<Output = Vec<EvalOutput>> + '_ {
        assert_eq!(
            states.len(),
            actions.len(),
            "LocalBankEval::eval_batch_owned states/actions length mismatch"
        );
        BankEvalFuture {
            collector: Rc::clone(&self.collector),
            model_id: self.model_id,
            parked_slot: None,
            pending_input: PendingEvalInput::Owned {
                states,
                actions,
                player_count,
            },
        }
    }
}

pub(super) fn noop_waker() -> Waker {
    Waker::noop().clone()
}

pub(super) fn flush_worker_pending(
    collector: &Rc<RefCell<BankCollector>>,
    unified_packed: bool,
    server_tx: &mpsc::Sender<ServerMsg>,
    reply_tx: &mpsc::Sender<WorkerReply>,
    in_flight_refs: &mut Vec<Option<Vec<PendingLeafRef>>>,
    free_tags: &mut Vec<usize>,
    in_flight_count: &mut usize,
) -> bool {
    #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
    if unified_packed {
        let mut to_send: Vec<(u8, PackedF16Slab, Vec<PendingLeafRef>)> = Vec::new();
        {
            let mut col = collector.borrow_mut();
            let nm = col.pending_slabs.len();
            for m in 0..nm {
                if col.pending_slabs[m].is_empty() {
                    continue;
                }
                let next_slab = col.recycled_slabs.pop().unwrap_or_else(|| {
                    let cap = if m == 0 { WORKER_FLUSH_CHUNK } else { 32 };
                    PackedF16Slab::with_capacity(cap, cap * 32)
                });
                let slab = std::mem::replace(&mut col.pending_slabs[m], next_slab);
                let refs = std::mem::replace(
                    &mut col.pending_slab_refs[m],
                    Vec::with_capacity(if m == 0 { WORKER_FLUSH_CHUNK } else { 32 }),
                );
                to_send.push((m as u8, slab, refs));
            }
        }
        for (model_id, slab, refs) in to_send {
            let tag = if let Some(t) = free_tags.pop() {
                in_flight_refs[t] = Some(refs);
                t
            } else {
                let t = in_flight_refs.len();
                in_flight_refs.push(Some(refs));
                t
            };
            *in_flight_count += 1;
            if server_tx
                .send(ServerMsg::SubmitPackedF16(WorkerPackedF16Submission {
                    tag,
                    model_id,
                    slab,
                    reply_tx: reply_tx.clone(),
                }))
                .is_err()
            {
                return false;
            }
        }
        return true;
    }
    let _ = unified_packed;
    let nm = collector.borrow().pending_items.len();
    for m in 0..nm {
        for kb in 0..NUM_K_BUCKETS {
            let (items, refs) = {
                let mut col = collector.borrow_mut();
                if col.pending_items[m][kb].is_empty() {
                    continue;
                }
                (
                    std::mem::take(&mut col.pending_items[m][kb]),
                    std::mem::take(&mut col.pending_refs[m][kb]),
                )
            };
            let tag = if let Some(t) = free_tags.pop() {
                in_flight_refs[t] = Some(refs);
                t
            } else {
                let t = in_flight_refs.len();
                in_flight_refs.push(Some(refs));
                t
            };
            *in_flight_count += 1;
            if server_tx
                .send(ServerMsg::Submit(WorkerSubmission {
                    tag,
                    model_id: m as u8,
                    items,
                    reply_tx: reply_tx.clone(),
                }))
                .is_err()
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn deliver_reply_to_collector(
    col: &mut BankCollector,
    refs: Vec<PendingLeafRef>,
    payload: ReplyPayload,
    ready_slots: &mut Vec<usize>,
) {
    let mut push_one = |lref: PendingLeafRef, ego_v: [f32; MAX_PLAYERS], logits: Vec<f32>| {
        let priors = softmax_from_logits(&logits);
        let Some(fslot) = col.fiber_slots[lref.fiber_slot].as_mut() else {
            debug_assert!(false, "missing active fiber eval slot {}", lref.fiber_slot);
            return;
        };
        fslot.results[lref.leaf_idx] = Some((ego_v, logits, priors));
        fslot.remaining -= 1;
        if fslot.remaining == 0
            && let Some(done) = col.fiber_slots[lref.fiber_slot].take()
        {
            let expected_len = done.results.len();
            let out_vec: Vec<EvalOutput> = done.results.into_iter().flatten().collect();
            debug_assert_eq!(out_vec.len(), expected_len);
            col.ready_outputs[lref.fiber_slot] = Some(out_vec);
            ready_slots.push(lref.fiber_slot);
        }
    };
    match payload {
        ReplyPayload::Vec(outputs) => {
            for (lref, (ego_v, logits)) in refs.into_iter().zip(outputs) {
                push_one(lref, ego_v, logits);
            }
        }
        #[cfg(all(feature = "metal-train", target_os = "macos", target_arch = "aarch64"))]
        ReplyPayload::Flat(flat) => {
            let mut offset = 0usize;
            for ((lref, ego_v), k_u16) in refs.into_iter().zip(flat.v_probs).zip(flat.tok_lens) {
                let k = usize::from(k_u16);
                let logits = if k > 0 {
                    let v = flat.logits_flat[offset..offset + k].to_vec();
                    offset += k;
                    v
                } else {
                    Vec::new()
                };
                push_one(lref, ego_v, logits);
            }
            debug_assert_eq!(offset, flat.logits_flat.len());
        }
    }
}
