use core::ffi::{c_int, c_short, c_uchar, c_uint, c_void};

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct QoaLmsC {
    pub history: [c_int; 4],
    pub weights: [c_int; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct QoaDescC {
    pub channels: c_uint,
    pub samplerate: c_uint,
    pub samples: c_uint,
    pub lms: [QoaLmsC; 8],
}

impl Default for QoaDescC {
    fn default() -> Self {
        Self {
            channels: 0,
            samplerate: 0,
            samples: 0,
            lms: [QoaLmsC::default(); 8],
        }
    }
}

extern "C" {
    pub fn qoa_encode(
        sample_data: *const c_short,
        qoa: *mut QoaDescC,
        out_len: *mut c_uint,
    ) -> *mut c_void;

    pub fn qoa_decode(
        bytes: *const c_uchar,
        size: c_int,
        file: *mut QoaDescC,
    ) -> *mut c_short;

    pub fn qoa_c_encode_into_buf(
        sample_data: *const c_short,
        qoa: *mut QoaDescC,
        bytes: *mut c_uchar,
    ) -> c_uint;

    pub fn qoa_c_decode_into_buf(
        bytes: *const c_uchar,
        size: c_int,
        qoa: *mut QoaDescC,
        sample_data: *mut c_short,
    ) -> c_uint;

    pub fn free(ptr: *mut c_void);
}
