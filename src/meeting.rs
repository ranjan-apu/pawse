use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use objc2::rc::Retained;
use objc2_foundation::NSString;

const SYSTEM_OBJECT: u32 = 1;
const PROCESS_LIST: u32 = fourcc(b"prs#");
const BUNDLE_ID: u32 = fourcc(b"pbid");
const RUNNING_INPUT: u32 = fourcc(b"piri");
const RUNNING_OUTPUT: u32 = fourcc(b"piro");
const SCOPE_GLOBAL: u32 = fourcc(b"glob");

// Call apps keep their audio stream open for the whole call, even when muted.
const CALL_APPS: [(&str, &str); 12] = [
    ("us.zoom.", "Zoom"),
    ("com.microsoft.teams", "Teams"),
    ("com.cisco.webex", "Webex"),
    ("Cisco-Systems.Spark", "Webex"),
    ("com.apple.FaceTime", "FaceTime"),
    ("com.tinyspeck.slackmacgap", "Slack"),
    ("com.hnc.Discord", "Discord"),
    ("com.skype.", "Skype"),
    ("com.microsoft.SkypeForBusiness", "Skype"),
    ("com.ringcentral.", "RingCentral"),
    ("com.logmein.", "GoTo"),
    ("com.amazon.Amazon-Chime", "Chime"),
];

const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        id: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        id: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

pub struct AudioProcess {
    pub bundle_id: String,
    pub input: bool,
    pub output: bool,
}

impl AudioProcess {
    pub fn call_app(&self) -> Option<&'static str> {
        let known = CALL_APPS
            .iter()
            .find(|(prefix, _)| self.bundle_id.starts_with(prefix));
        match known {
            Some(&(_, name)) => Some(name),
            None if self.input && !self.bundle_id.starts_with("com.apple.") => Some("Microphone"),
            None => None,
        }
    }
}

pub fn active_call() -> Option<&'static str> {
    let apps: Vec<_> = audio_processes()
        .iter()
        .filter_map(AudioProcess::call_app)
        .collect();
    apps.iter()
        .copied()
        .find(|&a| a != "Microphone")
        .or(apps.first().copied())
}

pub fn audio_processes() -> Vec<AudioProcess> {
    process_ids()
        .into_iter()
        .map(|id| AudioProcess {
            bundle_id: bundle_id(id).unwrap_or_default(),
            input: flag(id, RUNNING_INPUT),
            output: flag(id, RUNNING_OUTPUT),
        })
        .filter(|p| p.input || p.output)
        .collect()
}

fn address(selector: u32) -> Address {
    Address {
        selector,
        scope: SCOPE_GLOBAL,
        element: 0,
    }
}

fn read<T>(id: u32, selector: u32, data: *mut T, size: u32) -> Option<u32> {
    let mut size = size;
    let status = unsafe {
        AudioObjectGetPropertyData(
            id,
            &address(selector),
            0,
            ptr::null(),
            &mut size,
            data.cast(),
        )
    };
    (status == 0).then_some(size)
}

fn process_ids() -> Vec<u32> {
    let mut size = 0;
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            SYSTEM_OBJECT,
            &address(PROCESS_LIST),
            0,
            ptr::null(),
            &mut size,
        )
    };
    if status != 0 {
        return Vec::new();
    }
    let mut ids = vec![0u32; size as usize / size_of::<u32>()];
    match read(SYSTEM_OBJECT, PROCESS_LIST, ids.as_mut_ptr(), size) {
        Some(n) => ids.truncate(n as usize / size_of::<u32>()),
        None => ids.clear(),
    }
    ids
}

fn flag(id: u32, selector: u32) -> bool {
    let mut value = 0u32;
    read(id, selector, &mut value, size_of::<u32>() as u32).is_some() && value != 0
}

fn bundle_id(id: u32) -> Option<String> {
    let mut s: *mut NSString = ptr::null_mut();
    read(id, BUNDLE_ID, &mut s, size_of::<*mut NSString>() as u32)?;
    unsafe { Retained::from_raw(s) }.map(|s| s.to_string())
}
