//! Starting Begone when you sign in, without Windows' wait.
//!
//! Windows holds apps in its Run list back until the desktop has settled,
//! which can take minutes. A task of the user's own that runs at sign-in
//! isn't held back, and needs no administrator rights to make.

/// One task per Windows user: names are shared by everyone on the PC.
fn name() -> String {
    match std::env::var("USERNAME") {
        Ok(user) if !user.is_empty() => format!("Begone at sign-in ({user})"),
        _ => "Begone at sign-in".into(),
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Ordinary rights, on battery too, no time limit, and ordinary priority
/// (a task runs below it unless told otherwise).
fn definition(user: &str, exe: &str) -> String {
    let (user, exe) = (escape(user), escape(exe));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts Begone in the background when you sign in, so its search bar is ready. Turn it off in Begone's settings.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Enabled>true</Enabled>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--background</Arguments></Exec></Actions>
</Task>"#
    )
}

#[cfg(windows)]
mod com {
    use windows::core::{Interface, BSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::TaskScheduler::{
        IExecAction, ITaskFolder, ITaskService, TaskScheduler, TASK_CREATE_OR_UPDATE,
        TASK_LOGON_INTERACTIVE_TOKEN,
    };
    use windows::Win32::System::Variant::VARIANT;

    /// Run `f` with the user's task folder, on a thread of its own so the
    /// caller's COM setup doesn't matter.
    fn with<T: Send + 'static>(
        f: impl FnOnce(&ITaskFolder) -> windows::core::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        std::thread::spawn(move || {
            // SAFETY: COM is set up and torn down on this thread, and every
            // object is dropped before that.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let r = (|| {
                    let service: ITaskService =
                        CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
                    let none = VARIANT::default();
                    service.Connect(&none, &none, &none, &none)?;
                    f(&service.GetFolder(&BSTR::from("\\"))?)
                })();
                CoUninitialize();
                r
            }
        })
        .join()
        .map_err(|_| "Windows' task list didn't answer.".to_string())?
        .map_err(|e: windows::core::Error| e.message())
    }

    /// The program the task starts, if the task is there and on.
    pub fn target(name: String) -> Option<String> {
        with(move |folder| {
            // SAFETY: plain COM calls on objects made on this thread.
            unsafe {
                let task = folder.GetTask(&BSTR::from(name))?;
                if !task.Enabled()?.as_bool() {
                    return Ok(None);
                }
                let action: IExecAction = task.Definition()?.Actions()?.get_Item(1)?.cast()?;
                let mut path = BSTR::new();
                action.Path(&mut path)?;
                Ok(Some(path.to_string()))
            }
        })
        .ok()
        .flatten()
    }

    pub fn create(name: String, xml: String) -> Result<(), String> {
        with(move |folder| {
            let none = VARIANT::default();
            // SAFETY: as above.
            unsafe {
                folder.RegisterTask(
                    &BSTR::from(name),
                    &BSTR::from(xml),
                    TASK_CREATE_OR_UPDATE.0,
                    &none,
                    &none,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &none,
                )?;
            }
            Ok(())
        })
    }

    pub fn delete(name: String) -> Result<(), String> {
        with(move |folder| {
            // SAFETY: as above.
            unsafe {
                let name = BSTR::from(name);
                if folder.GetTask(&name).is_ok() {
                    folder.DeleteTask(&name, 0)?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(windows)]
mod on {
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// The last answer: asking takes a few milliseconds, and the bar asks
    /// each time it opens.
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

    pub fn is_on(exe: &Path) -> bool {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, on)) = *last {
            if at.elapsed() < Duration::from_secs(30) {
                return on;
            }
        }
        let on = super::com::target(super::name()).is_some_and(|t| {
            t.trim_matches('"')
                .eq_ignore_ascii_case(&exe.to_string_lossy())
        });
        *last = Some((Instant::now(), on));
        on
    }

    pub fn turn_on(exe: &Path) -> Result<(), String> {
        let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(d), Ok(u)) => format!("{d}\\{u}"),
            _ => return Err("Windows didn't say who is signed in.".into()),
        };
        let r = super::com::create(
            super::name(),
            super::definition(&user, &exe.to_string_lossy()),
        );
        forget();
        r
    }

    pub fn turn_off() -> Result<(), String> {
        let r = super::com::delete(super::name());
        forget();
        r
    }

    fn forget() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
#[cfg(windows)]
pub use on::{is_on, turn_off, turn_on};

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn task_is_made_read_back_and_removed() {
        let name = format!("Begone test {}", std::process::id());
        let exe = r"C:\Begone & co\begone-app.exe";
        let user = format!(
            "{}\\{}",
            std::env::var("USERDOMAIN").unwrap(),
            std::env::var("USERNAME").unwrap()
        );
        assert_eq!(com::target(name.clone()), None);
        com::create(name.clone(), definition(&user, exe)).expect("no administrator rights needed");
        let read = com::target(name.clone());
        com::delete(name.clone()).unwrap();
        assert_eq!(read.as_deref(), Some(exe));
        assert_eq!(com::target(name.clone()), None);
        com::delete(name).expect("removing it twice is fine");
    }
}
