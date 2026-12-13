//! The target for the host budget behind the accountant (pvec#337, issue 350).
//!
//! The input is a script: how much the local ceiling allows, how much the host allows, how often the host says no,
//! and then pairs of [op][size or index]. Every reservation is asked of an `Accountant` that has a host (and of a
//! clone of it, which shares both), and the host keeps its own books per class. What the target holds the two
//! books to is what the issue asks of them: after every step the accountant and the host hold the same bytes, a
//! refusal leaves both where they were (a local refusal never reaches the host), the host never holds more than it
//! allowed, a release is only ever of bytes the host held, and when every reservation is dropped both are zero.

use pvec_container::Limits;
use pvec_container::limits::{Accountant, ByteClass, HostBudget, LimitKind, Reservation};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// A host with a cap, a book per class and a no on every nth call. A `HostBudget` has to be a type (the trait is the
/// contract), and the books are what the target compares the accountant's to.
#[derive(Debug)]
struct Books {
    held: Mutex<[u64; 4]>,
    cap: u64,
    every: u64,
    calls: AtomicU64,
}

fn slot(class: ByteClass) -> usize {
    match class {
        ByteClass::Encoded => 0,
        ByteClass::Decoded => 1,
        ByteClass::Output => 2,
        _ => 3,
    }
}

impl Books {
    fn total(&self) -> u64 {
        self.held.lock().expect("books").iter().sum()
    }
}

impl HostBudget for Books {
    fn try_reserve(&self, class: ByteClass, bytes: u64) -> bool {
        let n = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        assert!(bytes > 0, "the host was asked for nothing");
        if self.every > 0 && n % self.every == 0 {
            return false;
        }
        let mut held = self.held.lock().expect("books");
        if held.iter().sum::<u64>() + bytes > self.cap {
            return false;
        }
        held[slot(class)] += bytes;
        true
    }

    fn release(&self, class: ByteClass, bytes: u64) {
        let mut held = self.held.lock().expect("books");
        held[slot(class)] =
            held[slot(class)].checked_sub(bytes).expect("a release of bytes the host did not hold");
    }
}

/// Refuse and release sequences against both books. The word is `ok` when nothing was refused, `host` or `local`
/// when only that side refused, and `both` when each did.
pub fn fuzz_budget_walk(data: &[u8]) -> String {
    let head = |i: usize| data.get(i).copied().unwrap_or(0);
    let local = [64u64, 256, 4096, 1 << 20][usize::from(head(0) % 4)];
    let cap = match head(1) {
        255 => u64::MAX,
        b => u64::from(b) * 16,
    };
    let books = Arc::new(Books {
        held: Mutex::new([0; 4]),
        cap,
        every: u64::from(head(2) % 8),
        calls: AtomicU64::new(0),
    });
    let limits = Limits { max_alloc_bytes: local, ..Limits::DEFAULT };
    let accountant = Accountant::with_host(&limits, books.clone());
    let clone = accountant.clone();
    let mut held: Vec<Reservation> = Vec::new();
    let (mut host_said_no, mut local_said_no) = (false, false);
    let mut at = 3;
    while at < data.len() && at < 3 + 2 * 64 {
        let (op, arg) = (data[at], head(at + 1));
        at += 2;
        let (live, host_total, calls) =
            (accountant.live(), books.total(), books.calls.load(Ordering::Relaxed));
        if op & 3 == 3 {
            if !held.is_empty() {
                drop(held.swap_remove(usize::from(arg) % held.len()));
            }
        } else {
            let class = [ByteClass::Decoded, ByteClass::Encoded, ByteClass::Output][usize::from(op & 3)];
            let size = (u64::from(arg) * 4) << if op & 4 != 0 { 8 } else { 0 };
            let who = if op & 8 != 0 { &clone } else { &accountant };
            match who.reserve_as(class, size) {
                Ok(r) => {
                    assert_eq!(r.bytes(), size);
                    held.push(r);
                }
                Err(e) => {
                    assert_eq!(
                        (accountant.live(), books.total()),
                        (live, host_total),
                        "a refusal held bytes"
                    );
                    match e.limit {
                        LimitKind::HostBudget => host_said_no = true,
                        LimitKind::AllocationBudget => {
                            local_said_no = true;
                            assert_eq!(
                                books.calls.load(Ordering::Relaxed),
                                calls,
                                "a local refusal asked the host"
                            );
                        }
                        other => panic!("a reservation refused with {other:?}"),
                    }
                }
            }
        }
        let sum: u64 = held.iter().map(Reservation::bytes).sum();
        assert_eq!(accountant.live(), sum, "the accountant holds what the reservations hold");
        assert_eq!(books.total(), sum, "the two books differ");
        assert!(books.total() <= cap && accountant.live() <= local, "a ceiling was passed");
        assert!(accountant.peak() >= accountant.live());
    }
    drop(held);
    assert_eq!((accountant.live(), clone.live(), books.total()), (0, 0, 0), "bytes left after every drop");
    match (host_said_no, local_said_no) {
        (false, false) => "ok",
        (true, false) => "host",
        (false, true) => "local",
        (true, true) => "both",
    }
    .to_string()
}
