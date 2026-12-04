//! How much a program may do compared with us. Windows (UIPI) lets a program act on the
//! windows of programs with the same or less trust only: Task Manager, Services and anything
//! else run as administrator are out of reach of a lumidock that was not.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// The integrity level of a process (`0x2000` medium, `0x3000` high, ...); `None` if it cannot
/// be read.
fn level_of(process: HANDLE) -> Option<u32> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let level = token_level(token);
        let _ = CloseHandle(token);
        level
    }
}

/// SAFETY: `token` is open with `TOKEN_QUERY`.
unsafe fn token_level(token: HANDLE) -> Option<u32> {
    unsafe {
        let mut needed = 0;
        // Asks how much room the answer takes; fails by design.
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut needed);
        if needed == 0 {
            return None;
        }
        // Aligned for the structure the answer starts with.
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
        .ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let sid = label.Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        (count > 0).then(|| *GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

/// Whether the process runs with more rights than we do, so that no hook can be put into it
/// and no animation setting of its windows changed. `false` when either cannot be read.
pub fn outranks_us(pid: u32) -> bool {
    let ours = level_of(unsafe { GetCurrentProcess() });
    let theirs = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .ok()
        .and_then(|process| {
            let level = level_of(process);
            unsafe {
                let _ = CloseHandle(process);
            }
            level
        });
    matches!((ours, theirs), (Some(ours), Some(theirs)) if theirs > ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_level_can_be_read_and_is_at_least_medium() {
        let level = level_of(unsafe { GetCurrentProcess() }).expect("a level");
        assert!(level >= 0x2000, "{level:#x}");
    }

    #[test]
    fn we_do_not_outrank_ourselves() {
        assert!(!outranks_us(std::process::id()));
    }

    #[test]
    fn a_process_that_cannot_be_opened_does_not_outrank_us() {
        // No process has this id.
        assert!(!outranks_us(u32::MAX));
    }
}
