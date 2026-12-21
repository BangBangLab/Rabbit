//! Run the Windows Installer through the system consent dialog. No elevation
//! token or password is ever obtained by the editor or the restart worker.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0},
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    },
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

/// Only an explicitly unpackaged process may run the standalone updater.
/// A packaged app receives its updates through Windows, including when
/// the identity probe cannot return the name.
pub fn has_package_identity() -> bool {
    let mut length = 0;
    // SAFETY: this documented size query passes a writable length and no
    // output buffer. A packaged caller should get ERROR_INSUFFICIENT_BUFFER.
    let status = unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) };
    status != APPMODEL_ERROR_NO_PACKAGE
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

fn system_directory() -> io::Result<PathBuf> {
    let mut path = vec![0; 32768];
    // SAFETY: the output buffer contains exactly the advertised number of u16s.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if n == 0 || n >= path.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(&path[..n])))
}

fn arguments(package: &Path) -> io::Result<Vec<u16>> {
    if !package.is_absolute()
        || package.extension() != Some(OsStr::new("msi"))
        || package.as_os_str().encode_wide().any(|c| c == 0 || c == 34)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut args = OsString::from("/i \"");
    args.push(package);
    args.push("\" /passive /norestart MSIRESTARTMANAGERCONTROL=Disable");
    Ok(wide(&args))
}

/// Wait for MSI completion. The caller checks the returned Windows status,
/// including cancellation and success with a pending OS restart.
pub fn install_msi(package: &Path) -> io::Result<u32> {
    if has_package_identity() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let directory = system_directory()?;
    let installer = wide(directory.join("msiexec.exe").as_os_str());
    let cwd = wide(directory.as_os_str());
    let parameters = arguments(package)?;
    let verb = wide(OsStr::new("runas"));
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: installer.as_ptr(),
        lpParameters: parameters.as_ptr(),
        lpDirectory: cwd.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: dedicated worker main thread, no shared COM objects. A successful
    // initialization (including S_FALSE) is paired with one CoUninitialize.
    let init = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    if init < 0 {
        return Err(io::Error::other("COM initialization failed"));
    }
    // SAFETY: the four NUL-terminated strings stay alive for the synchronous
    // API call and request is writable for the duration of the call.
    let launched = unsafe { ShellExecuteExW(&mut request) };
    let error = io::Error::last_os_error();
    // SAFETY: balances initialization on this thread above.
    unsafe { CoUninitialize() };
    if launched == 0 {
        if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            return Ok(ERROR_CANCELLED);
        }
        return Err(error);
    }
    let process = request.hProcess;
    if process.is_null() {
        return Err(io::Error::other("No installer process"));
    }
    let mut code = 0;
    // SAFETY: SEE_MASK_NOCLOSEPROCESS returned an owned process handle. The
    // exit-code pointer is valid and we close the handle on both paths.
    let done = unsafe {
        WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(process, &mut code) != 0
    };
    let error = io::Error::last_os_error();
    // SAFETY: no remaining uses of this handle.
    unsafe { CloseHandle(process) };
    if done { Ok(code) } else { Err(error) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_absolute_msi_path_can_reach_the_installer() {
        let args = arguments(Path::new(r"C:\用户 目录\Rabbit.msi")).unwrap();
        assert_eq!(
            String::from_utf16(&args[..args.len() - 1]).unwrap(),
            r#"/i "C:\用户 目录\Rabbit.msi" /passive /norestart MSIRESTARTMANAGERCONTROL=Disable"#
        );
        for bad in [
            "test.msi",
            r"C:\Rabbit.exe",
            "C:\\test\"\n\\x.msi",
            "C:\\test\0x.msi",
        ] {
            assert!(arguments(Path::new(bad)).is_err());
        }
        assert!(system_directory().unwrap().join("msiexec.exe").is_file());
    }
}
