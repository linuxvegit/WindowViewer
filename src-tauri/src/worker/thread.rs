//! Win32 STA worker thread. `CoInitialize`(STA) + `GetMessage` loop.
//! Receives commands via `PostThreadMessage(WM_USER_CMD)` with a
//! Box<WorkerCmd> smuggled in lparam. See spec §3.1, ADR-0002.

use crate::worker::commands::{handle, ControlFlow, WorkerCmd};
use crate::worker::state::WorkerState;
use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use tokio::sync::mpsc as tokio_mpsc;
use tracing::{error, info};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, TranslateMessage, MSG,
    PM_NOREMOVE, WM_APP,
};

const WM_USER_CMD: u32 = WM_APP + 1;
const WM_USER_QUIT: u32 = WM_APP + 2;

pub struct WorkerHandle {
    pub tx: tokio_mpsc::UnboundedSender<WorkerCmd>,
    pub join: JoinHandle<()>,
    thread_id: u32,
}

impl WorkerHandle {
    pub fn request_shutdown(&self) {
        // SAFETY: `thread_id` was obtained from the worker via `GetCurrentThreadId`;
        // posting WM_USER_QUIT is a synchronous request that does not transfer
        // ownership of any heap data.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_USER_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Spawn the worker thread.
///
/// Blocks until `CoInitializeEx` succeeds and the message queue exists,
/// then returns the handle (including the worker's real `GetCurrentThreadId`
/// so the supervisor can `PostThreadMessage` it).
#[must_use]
#[allow(
    clippy::expect_used,
    reason = "Thread::spawn only fails when the OS is out of resources; that is fatal at startup."
)]
pub fn spawn() -> WorkerHandle {
    let (tx, mut rx) = tokio_mpsc::unbounded_channel::<WorkerCmd>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<u32>();

    let join = thread::Builder::new()
        .name("ww-win32-worker".into())
        .spawn(move || {
            // 1. Init COM as STA — MUST happen on this thread, not the main thread.
            // SAFETY: First COM init on this thread; passing `None` for pvReserved
            // and `COINIT_APARTMENTTHREADED` is the documented STA pattern.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_err() {
                error!(?hr, "CoInitializeEx(STA) failed");
                let _ = ready_tx.send(0);
                return;
            }
            info!("worker thread CoInitialize(STA) OK");

            // 2. Force the message queue to materialize before any `PostThreadMessage`
            //    can succeed. `PeekMessageW` with `PM_NOREMOVE` is the documented
            //    way to do this without consuming anything.
            // SAFETY: `throwaway` is a valid `MSG` slot; `None` HWND means "any window
            // on this thread"; `PM_NOREMOVE` leaves the queue untouched.
            let thread_id = unsafe { GetCurrentThreadId() };
            let mut throwaway = MSG::default();
            let _ = unsafe { PeekMessageW(&mut throwaway, None, 0, 0, PM_NOREMOVE) };

            // 3. Spawn forwarder: tokio mpsc → PostThreadMessage.
            //    On `PostThreadMessageW` failure (worker dead) we MUST reclaim
            //    the boxed cmd via `Box::from_raw` to avoid leaking it.
            let _forwarder = thread::Builder::new()
                .name("ww-cmd-forwarder".into())
                .spawn(move || {
                    while let Some(cmd) = rx.blocking_recv() {
                        let boxed: Box<WorkerCmd> = Box::new(cmd);
                        let raw_ptr: *mut WorkerCmd = Box::into_raw(boxed);
                        // Pointer→isize cast: on Windows `isize == size_of::<usize>()`
                        // and the receiver immediately reconstructs the pointer.
                        #[allow(
                            clippy::cast_possible_wrap,
                            reason = "Win32 LPARAM is isize-sized; pointer round-trip is safe."
                        )]
                        let raw: isize = raw_ptr as isize;
                        // SAFETY: `WM_USER_CMD` carries an lparam we own
                        // (a Box leaked into a raw pointer); the receiver claims it.
                        let res = unsafe {
                            PostThreadMessageW(thread_id, WM_USER_CMD, WPARAM(0), LPARAM(raw))
                        };
                        if res.is_err() {
                            // Worker thread is gone — reclaim the Box to avoid leak.
                            // SAFETY: `raw` came from `Box::into_raw` on the line
                            // above and was not yet observed by anyone else, so it
                            // is still uniquely owned by us.
                            #[allow(
                                clippy::cast_possible_wrap,
                                reason = "Reverse of the safe isize round-trip above."
                            )]
                            let _ = unsafe { Box::from_raw(raw as *mut WorkerCmd) };
                            break;
                        }
                    }
                })
                .expect("spawn cmd forwarder");

            let _ = ready_tx.send(thread_id);

            // 4. Run message loop.
            let mut state = WorkerState::new();
            let mut msg = MSG::default();
            loop {
                // SAFETY: `msg` is a valid `MSG` slot owned by this thread;
                // `None` HWND filters to messages for this thread; min/max=0
                // selects all messages.
                let value: i32 = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
                if value <= 0 {
                    // 0 = WM_QUIT, -1 = error (treat both as termination signals).
                    break;
                }

                match msg.message {
                    WM_USER_CMD => {
                        // lparam carries a raw `*mut WorkerCmd` produced by the
                        // forwarder via `Box::into_raw`. We MUST `Box::from_raw`
                        // to reclaim ownership (otherwise the cmd leaks).
                        #[allow(
                            clippy::cast_possible_wrap,
                            reason = "isize→ptr is the reverse of the forwarder's safe cast."
                        )]
                        let raw = msg.lParam.0 as *mut WorkerCmd;
                        if raw.is_null() {
                            continue;
                        }
                        // SAFETY: The forwarder is the sole producer of
                        // `WM_USER_CMD`, and it always supplies a non-null
                        // pointer created from `Box::into_raw` immediately
                        // before the post. Ownership transfers to us here.
                        let cmd = unsafe { Box::from_raw(raw) };
                        if handle(*cmd, &mut state) == ControlFlow::Shutdown {
                            break;
                        }
                    }
                    WM_USER_QUIT => break,
                    _ => {
                        // SAFETY: `msg` is a fully initialized message returned
                        // by `GetMessageW` immediately above.
                        let _ = unsafe { TranslateMessage(&msg) };
                        // SAFETY: same as above.
                        unsafe { DispatchMessageW(&msg) };
                    }
                }
            }

            // SAFETY: Balances the earlier `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
            info!("worker thread exiting");
        })
        .expect("spawn worker thread");

    let thread_id = ready_rx.recv().unwrap_or(0);
    WorkerHandle {
        tx,
        join,
        thread_id,
    }
}
