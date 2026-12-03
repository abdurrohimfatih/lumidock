//! Leaves evidence behind: panics go to the log, hardware faults also write a minidump.

use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::Threading::*;

static DUMP_DIR: OnceLock<PathBuf> = OnceLock::new();

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

pub fn install(dump_dir: PathBuf) {
    let _ = DUMP_DIR.set(dump_dir);
    std::panic::set_hook(Box::new(|info| {
        log::error!(
            "panic: {info}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
        log::logger().flush();
    }));
    unsafe {
        SetUnhandledExceptionFilter(Some(on_exception));
    }
}

unsafe extern "system" fn on_exception(pointers: *const EXCEPTION_POINTERS) -> i32 {
    let Some(dir) = DUMP_DIR.get() else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    let path = dir.join(format!("lumidock-{}.dmp", std::process::id()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| File::create(&path))
        .map(|file| unsafe {
            let exception = MINIDUMP_EXCEPTION_INFORMATION {
                ThreadId: GetCurrentThreadId(),
                ExceptionPointers: pointers.cast_mut(),
                ClientPointers: false.into(),
            };
            MiniDumpWriteDump(
                GetCurrentProcess(),
                GetCurrentProcessId(),
                HANDLE(file.as_raw_handle()),
                MiniDumpNormal,
                Some(&exception),
                None,
                None,
            )
        });
    log::error!(
        "unhandled exception; minidump {} -> {written:?}",
        path.display()
    );
    log::logger().flush();
    EXCEPTION_CONTINUE_SEARCH
}
