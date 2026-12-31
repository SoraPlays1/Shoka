//! Starts Java, also where it can't start by itself.
//!
//! Java reads the paths of its own files in the computer's code page. Under a Windows user name with letters that aren't in it,
//! such as an Arabic name on an English computer, it doesn't even find itself. A program can ask for a code page of its own though,
//! and Shoka's is UTF-8, which has every letter (see `windows-app-manifest.xml`). So there, Shoka starts itself once more and runs
//! Java inside that process.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tokio::process::Command;

const RUN_JAVA: &str = "--run-java";

/// Runs the Java in `home`. What Java should do has to be added as arguments. `shoka` is the program that calls [`run_if_asked`].
pub(crate) fn command(home: &Path, shoka: &Path) -> Command {
    if !cfg!(windows) || home.as_os_str().is_ascii() {
        return Command::new(home.join("bin").join(if cfg!(windows) { "java.exe" } else { "java" }));
    }
    let mut command = Command::new(shoka);
    command.arg(RUN_JAVA).arg(home);
    command
}

/// If this process was started to run Java, does that and returns its exit code. Has to come before anything else in `main`.
pub fn run_if_asked() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != RUN_JAVA {
        return None;
    }
    let home = PathBuf::from(args.next()?);
    Some(run(&home, args).unwrap_or_else(|e| {
        eprintln!("Java could not start: {e}");
        1
    }))
}

#[cfg(not(windows))]
fn run(_: &Path, _: impl Iterator<Item = OsString>) -> Result<i32, String> {
    Err("this is only needed on Windows".into())
}

/// Does what Java's own `java.exe` does, which is little more than calling `JLI_Launch` in the `jli.dll` next to it.
#[cfg(windows)]
fn run(home: &Path, args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    use std::ffi::{c_char, c_int, CString};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Globalization::{GetACP, CP_UTF8};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, SetDllDirectoryW, LOAD_WITH_ALTERED_SEARCH_PATH};

    /// From `java.h` in the JDK. The packager that comes with Java makes programs that call it the same way.
    type Launch = unsafe extern "C" fn(
        argc: c_int,
        argv: *mut *mut c_char,
        jargc: c_int,
        jargv: *const *const c_char,
        appclassc: c_int,
        appclassv: *const *const c_char,
        fullversion: *const c_char,
        dotversion: *const c_char,
        pname: *const c_char,
        lname: *const c_char,
        javaargs: u8,
        cpwildcard: u8,
        javaw: u8,
        ergo: i32,
    ) -> c_int;

    // SAFETY: takes nothing and only returns a number.
    if unsafe { GetACP() } != CP_UTF8 {
        return Err("this needs Windows 10 version 1903 or newer".into());
    }
    let bin = std::path::absolute(home).map_err(|e| e.to_string())?.join("bin");
    let mut argv = Vec::new();
    for arg in std::iter::once(bin.join("java.exe").into_os_string()).chain(args) {
        let arg = arg.into_string().map_err(|a| format!("{} is not valid text", a.display()))?;
        // Java keeps these for as long as the process runs, so they are never freed.
        argv.push(CString::new(arg).map_err(|e| e.to_string())?.into_raw());
    }
    let argc = argv.len() as c_int;
    argv.push(null_mut());

    let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    // SAFETY: both paths end in a zero and outlive the calls, and `Launch` is how Java declares the function.
    let launch: Launch = unsafe {
        // Java's libraries look for each other next to the program, which is java.exe otherwise.
        SetDllDirectoryW(wide(&bin).as_ptr());
        let jli = LoadLibraryExW(wide(&bin.join("jli.dll")).as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if jli.is_null() {
            return Err(format!("jli.dll: {}", std::io::Error::last_os_error()));
        }
        let launch = GetProcAddress(jli, c"JLI_Launch".as_ptr().cast()).ok_or("jli.dll has no JLI_Launch")?;
        std::mem::transmute(launch)
    };
    let (none, java) = (c"".as_ptr(), c"java".as_ptr());
    // SAFETY: `argv` has `argc` strings and a null after them, and the counts of the empty lists are zero.
    Ok(unsafe { launch(argc, argv.as_mut_ptr(), 0, null(), 0, null(), none, none, java, java, 0, 0, 0, 0) })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn java_only_needs_help_in_folders_it_cannot_read() {
        let program = |home: &str| command(Path::new(home), Path::new("shoka.exe")).as_std().get_program().to_os_string();
        assert_eq!(program(r"C:\Users\sam\java"), r"C:\Users\sam\java\bin\java.exe");
        for home in [r"C:\Users\محمد\java", r"C:\Users\José\java"] {
            assert_eq!(program(home), "shoka.exe");
        }
    }
}
