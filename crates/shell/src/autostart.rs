//! Starting with Windows, as a Task Scheduler task for this user: no administrator
//! rights, and no waiting in Explorer's queue of startup programs.
//!
//! `LUMIDOCK_TASK_NAME` replaces the task's name, for tests.

use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE,
    TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA, TASK_TRIGGER_LOGON,
    TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface, Result};

const NAME: &str = "lumidock";
/// What the task passes, so that the program waits for Explorer first.
pub const STARTUP_ARGUMENT: &str = "--startup";

fn name() -> String {
    std::env::var("LUMIDOCK_TASK_NAME").unwrap_or_else(|_| NAME.into())
}

fn root() -> Result<(ITaskService, ITaskFolder)> {
    unsafe {
        // Already initialized on the UI thread; "changed mode" would be fine too.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        let folder = service.GetFolder(&BSTR::from("\\"))?;
        Ok((service, folder))
    }
}

/// Whether the task exists and starts a program that is still there.
pub fn enabled() -> bool {
    root()
        .and_then(|(_, folder)| unsafe { folder.GetTask(&BSTR::from(name())) })
        .and_then(|task| unsafe { task.Enabled() })
        .is_ok_and(|enabled| enabled.as_bool())
}

fn user() -> String {
    let variable = |name: &str| std::env::var(name).unwrap_or_default();
    format!("{}\\{}", variable("USERDOMAIN"), variable("USERNAME"))
}

fn register(program: &std::path::Path) -> Result<()> {
    let (service, folder) = root()?;
    let yes = VARIANT_BOOL::from(true);
    let no = VARIANT_BOOL::from(false);
    let user = BSTR::from(user());
    unsafe {
        let task = service.NewTask(0)?;
        task.RegistrationInfo()?
            .SetDescription(&BSTR::from("Starts lumidock when you sign in to Windows"))?;

        let principal = task.Principal()?;
        principal.SetUserId(&user)?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;

        let trigger: ILogonTrigger = task.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
        trigger.SetUserId(&user)?;

        let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&BSTR::from(program.to_string_lossy().as_ref()))?;
        action.SetArguments(&BSTR::from(STARTUP_ARGUMENT))?;
        if let Some(folder) = program.parent() {
            action.SetWorkingDirectory(&BSTR::from(folder.to_string_lossy().as_ref()))?;
        }

        // The defaults are meant for background chores; a dock is none.
        let settings = task.Settings()?;
        settings.SetPriority(4)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetDisallowStartIfOnBatteries(no)?;
        settings.SetStopIfGoingOnBatteries(no)?;
        settings.SetStartWhenAvailable(yes)?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;

        let none = VARIANT::default();
        folder.RegisterTaskDefinition(
            &BSTR::from(name()),
            &task,
            TASK_CREATE_OR_UPDATE.0,
            &none,
            &none,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &none,
        )?;
    }
    Ok(())
}

/// The task's name before the program was called lumidock.
const LEGACY_NAME: &str = "im-dock";

/// Replaces the task of the old name, which starts a program that no longer exists, by one
/// of the current name for this program, if it was switched on. Does nothing without it.
pub fn migrate_legacy() {
    if std::env::var_os("LUMIDOCK_TASK_NAME").is_some() {
        return;
    }
    let Ok((_, folder)) = root() else {
        return;
    };
    let old = BSTR::from(LEGACY_NAME);
    let Ok(task) = (unsafe { folder.GetTask(&old) }) else {
        return;
    };
    let was_on = unsafe { task.Enabled() }.is_ok_and(|enabled| enabled.as_bool());
    let _ = unsafe { folder.DeleteTask(&old, 0) };
    log::info!(
        "autostart: task {LEGACY_NAME} replaced (it was {})",
        if was_on { "on" } else { "off" }
    );
    if was_on && let Err(e) = set(true) {
        log::warn!("autostart: cannot start with Windows under the new name: {e}");
    }
}

/// Turns starting with Windows on (for the program running now) or off.
pub fn set(on: bool) -> std::result::Result<(), String> {
    let result = if on {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        register(&program)
    } else if enabled() {
        root().and_then(|(_, folder)| unsafe { folder.DeleteTask(&BSTR::from(name()), 0) })
    } else {
        Ok(())
    };
    result.map_err(|e| e.to_string())?;
    log::info!("autostart {}", if on { "on" } else { "off" });
    Ok(())
}
