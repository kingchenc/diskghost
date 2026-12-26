//! The way from the app to its repository: one fixed page, opened in the user's own
//! browser. The page of the app asks for it without saying which.

/// The only address this app opens.
const ADDRESS: &str = env!("CARGO_PKG_REPOSITORY");

#[tauri::command]
pub async fn open_repository() -> Result<(), String> {
    crate::blocking(|| open(ADDRESS)).await
}

#[cfg(windows)]
fn open(address: &str) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, how: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            what: *const u16,
            file: *const u16,
            args: *const u16,
            folder: *const u16,
            show: i32,
        ) -> isize;
    }
    const ONE_THREAD_WITHOUT_DDE: u32 = 0x2 | 0x4;
    const SHOW_NORMAL: i32 = 1;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (what, address) = (wide("open"), wide(address));
    let none = std::ptr::null();
    // SAFETY: both texts end with a zero and outlive the call. Browsers that are
    // started by COM need it on this thread; it is given back where it was taken.
    let done = unsafe {
        let com = CoInitializeEx(std::ptr::null_mut(), ONE_THREAD_WITHOUT_DDE);
        let done = ShellExecuteW(
            std::ptr::null_mut(),
            what.as_ptr(),
            address.as_ptr(),
            none,
            none,
            SHOW_NORMAL,
        );
        if com >= 0 {
            CoUninitialize();
        }
        done
    };
    if done > 32 {
        Ok(())
    } else {
        Err(format!("no browser could be opened (error {done})"))
    }
}

#[cfg(not(windows))]
fn open(address: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut run = std::process::Command::new(program);
    run.arg(address);
    // An AppImage puts its own libraries before the system's; a browser that is
    // started with them falls over.
    if let Some(own) = std::env::var_os("APPDIR").filter(|dir| !dir.is_empty()) {
        for (name, value) in std::env::vars_os() {
            match without(&value, &own) {
                Some(rest) if rest.is_empty() => drop(run.env_remove(name)),
                Some(rest) => drop(run.env(name, rest)),
                None => {}
            }
        }
    }
    let mut child = run.spawn().map_err(|e| format!("{program}: {e}"))?;
    // It can live as long as the browser does.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A variable's value, a list with `:` or one path, without what lies in `dir`.
/// Nothing where none of it does.
#[cfg(not(windows))]
fn without(value: &std::ffi::OsStr, dir: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let own = |path: &std::path::PathBuf| path.starts_with(dir);
    let parts: Vec<_> = std::env::split_paths(value).collect();
    if !parts.iter().any(own) {
        return None;
    }
    std::env::join_paths(parts.iter().filter(|p| !own(p))).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_address_is_the_repositorys_page() {
        assert_eq!(super::ADDRESS, "https://github.com/kingchenc/diskghost");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_browser_gets_nothing_of_an_appimage() {
        let without = |value: &str| {
            let rest = super::without(value.as_ref(), "/tmp/.mount_x".as_ref());
            rest.map(|r| r.into_string().unwrap())
        };
        assert_eq!(without("/usr/lib:/tmp/.mount_xy"), None);
        assert_eq!(without("en_US.UTF-8"), None);
        assert_eq!(without("/tmp/.mount_x/usr/lib"), Some(String::new()));
        let list = "/tmp/.mount_x/usr/bin:/usr/bin:/tmp/.mount_x/bin:/bin";
        assert_eq!(without(list), Some("/usr/bin:/bin".into()));
    }
}
