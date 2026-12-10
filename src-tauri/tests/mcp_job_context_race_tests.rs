//! Shared job context under contention: the per-session call cap and the first-valid-submit
//! rule must hold when many threads race on the same `McpJobContext`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use pob_ai::mcp_server::mcp_job_context::{Explanation, McpJobContext, MAX_TOOL_CALLS};

fn ctx() -> Arc<McpJobContext> {
    let ids: BTreeSet<String> = (0..40).map(|i| format!("c{i}")).collect();
    Arc::new(McpJobContext::new(ids, BTreeMap::new()))
}

#[test]
fn tool_call_cap_admits_exactly_the_cap_under_contention() {
    let c = ctx();
    let admitted = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(64));
    let handles: Vec<_> = (0..64)
        .map(|_| {
            let (c, admitted, barrier) = (c.clone(), admitted.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                if c.take_call() {
                    admitted.fetch_add(1, Ordering::SeqCst);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(admitted.load(Ordering::SeqCst), MAX_TOOL_CALLS as usize);
}

#[test]
fn detail_call_is_admitted_once() {
    let c = ctx();
    let wins: usize = (0..32)
        .map(|_| {
            let c = c.clone();
            std::thread::spawn(move || c.take_detail_call())
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap() as usize)
        .sum();
    assert_eq!(wins, 1);
}

#[test]
fn only_one_explanation_batch_is_stored_under_contention() {
    let c = ctx();
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let (c, barrier) = (c.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                c.submit_explanations(vec![Explanation {
                    combo_id: format!("c{i}"),
                    text: format!("writer {i}"),
                }])
                .is_ok()
            })
        })
        .collect();
    let ok = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|&b| b)
        .count();
    assert_eq!(ok, 1);
    let stored = c.take_explanations().unwrap();
    assert_eq!(stored.len(), 1);
    assert!(c.take_explanations().is_none(), "taken once");
}
