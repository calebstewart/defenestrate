//! A PAM module for the tests in `src/backend/tty/pam/pretend.rs`, which compile it by
//! itself and are the only ones to use it. What it does is in the service file:
//!
//!     auth required /tmp/x/module.so MOOD PASSWORD
//!
//! The password is in hexadecimal and scrambled, so that it is in no file as it is.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{null, null_mut},
    slice,
    time::Duration,
};

const PAM_SUCCESS: c_int = 0;
const PAM_AUTH_ERR: c_int = 7;
const PAM_AUTHINFO_UNAVAIL: c_int = 9;
const PAM_CONV: c_int = 5;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;

/// As in `pretend.rs`.
const SCRAMBLE: u8 = 0x55;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

#[repr(C)]
struct Conversation {
    converse: extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

// From the libpam that loads this.
unsafe extern "C" {
    fn pam_get_item(handle: *const c_void, kind: c_int, item: *mut *const c_void) -> c_int;
    fn strlen(text: *const c_char) -> usize;
    fn free(memory: *mut c_void);
}

/// Say or ask something. What the answer was, or the error.
unsafe fn ask(handle: *mut c_void, style: c_int, text: &CStr) -> Result<Vec<u8>, c_int> {
    unsafe {
        let mut item = null();
        let status = pam_get_item(handle, PAM_CONV, &mut item);
        if status != PAM_SUCCESS {
            return Err(status);
        }
        let talk = &*item.cast::<Conversation>();
        let message = Message {
            style,
            text: text.as_ptr(),
        };
        let (mut messages, mut responses) = (&raw const message, null_mut());
        let status = (talk.converse)(1, &mut messages, &mut responses, talk.data);
        if status != PAM_SUCCESS {
            return Err(status);
        }
        let answer = (*responses).text;
        let mut said = Vec::new();
        if !answer.is_null() {
            said = slice::from_raw_parts(answer.cast::<u8>(), strlen(answer)).to_vec();
            free(answer.cast());
        }
        free(responses.cast());
        Ok(said)
    }
}

fn is(answer: &[u8], scrambled: &str) -> bool {
    let bytes = answer.iter().map(|byte| format!("{:02x}", byte ^ SCRAMBLE));
    bytes.collect::<String>() == scrambled
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pam_sm_authenticate(
    handle: *mut c_void,
    _flags: c_int,
    count: c_int,
    words: *const *const c_char,
) -> c_int {
    let word = |at: usize| unsafe {
        assert!(at < count as usize);
        CStr::from_ptr(*words.add(at)).to_str().unwrap()
    };
    // Many call it that if they get no answer.
    let wrong = |_| PAM_AUTH_ERR;
    let check = || unsafe {
        // Anybody may say something first.
        if word(0) == "talks" {
            ask(handle, PAM_ERROR_MSG, c"Two tries\n left")?;
        }
        if word(0) == "shows" {
            ask(handle, PAM_PROMPT_ECHO_ON, c"Code: ").map_err(wrong)?;
        }
        let answer = ask(handle, PAM_PROMPT_ECHO_OFF, c"Password: ")?;
        match word(0) {
            "asks-again" => {
                ask(handle, PAM_PROMPT_ECHO_OFF, c"Code: ").map_err(wrong)?;
            }
            "crashes" => null_mut::<u8>().write_volatile(1),
            "hangs" => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            "cannot-tell" => return Err(PAM_AUTHINFO_UNAVAIL),
            _ => {}
        }
        if is(&answer, word(1)) {
            Ok(())
        } else {
            Err(PAM_AUTH_ERR)
        }
    };
    check().err().unwrap_or(PAM_SUCCESS)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pam_sm_setcred(
    _handle: *mut c_void,
    _flags: c_int,
    _count: c_int,
    _words: *const *const c_char,
) -> c_int {
    PAM_SUCCESS
}
