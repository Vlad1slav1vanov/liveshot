#[cfg(target_os = "linux")]
pub(crate) fn reduced_motion() -> bool {
    false
}
#[cfg(target_os = "macos")]
pub(crate) fn reduced_motion() -> bool {
    unsafe extern "C" {
        fn ls_reduce_motion() -> bool;
    }
    unsafe { ls_reduce_motion() }
}
#[cfg(windows)]
pub(crate) fn reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut animate = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut animate).cast(),
            0,
        );
    }
    animate == 0
}
