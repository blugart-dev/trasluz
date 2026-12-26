//! The languages the user chose in the operating system, best first.

/// What the environment says, as tags such as `es_ES.UTF-8`. The first
/// variable that is set decides; `C` and `POSIX` are plain English.
#[cfg(not(windows))]
fn from_environment() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub(super) fn preferred_languages() -> Vec<String> {
    from_environment().into_iter().collect()
}

/// A program started from the Finder has no `LANG`.
#[cfg(target_os = "macos")]
pub(super) fn preferred_languages() -> Vec<String> {
    match from_environment() {
        Some(tag) => vec![tag],
        None => core_foundation::preferred_languages(),
    }
}

#[cfg(target_os = "macos")]
mod core_foundation {
    use std::ffi::{CStr, c_char, c_void};

    type Reference = *const c_void;

    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> Reference;
        fn CFArrayGetCount(array: Reference) -> isize;
        fn CFArrayGetValueAtIndex(array: Reference, index: isize) -> Reference;
        fn CFStringGetCString(
            string: Reference,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: Reference);
    }

    pub(super) fn preferred_languages() -> Vec<String> {
        let mut found = Vec::new();
        // SAFETY: the array is ours until it is released, its elements are
        // strings that live as long as it, and the buffer is as long as said.
        unsafe {
            let array = CFLocaleCopyPreferredLanguages();
            if array.is_null() {
                return found;
            }
            for index in 0..CFArrayGetCount(array) {
                let string = CFArrayGetValueAtIndex(array, index);
                let mut buffer = [0 as c_char; 64];
                let size = buffer.len() as isize;
                if !string.is_null()
                    && CFStringGetCString(string, buffer.as_mut_ptr(), size, UTF8) != 0
                {
                    let tag = CStr::from_ptr(buffer.as_ptr());
                    found.push(tag.to_string_lossy().into_owned());
                }
            }
            CFRelease(array);
        }
        found
    }
}

/// The languages of the Windows interface.
#[cfg(windows)]
pub(super) fn preferred_languages() -> Vec<String> {
    /// Ask for names such as `es-ES` instead of numbers.
    const MUI_LANGUAGE_NAME: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(
            flags: u32,
            count: *mut u32,
            buffer: *mut u16,
            length: *mut u32,
        ) -> i32;
    }

    let mut count = 0u32;
    let mut length = 0u32;
    // SAFETY: without a buffer and with length 0, only the length is written.
    let measured = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    if measured == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: the buffer has the length that is passed along with it.
    let filled = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    if filled == 0 {
        return Vec::new();
    }
    // Each name ends in a zero, and the list in another.
    buffer
        .split(|&unit| unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_names_the_languages_of_the_user() {
        let tags = super::preferred_languages();
        assert!(!tags.is_empty());
        assert!(tags.iter().all(|tag| tag.is_ascii() && tag.len() >= 2));
    }
}
