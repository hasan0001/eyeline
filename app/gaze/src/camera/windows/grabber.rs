//! The Sample Grabber of DirectShow, which hands on the pictures that go through it. It is part of every Windows (`qedit.dll`), but
//! Microsoft has taken it out of its header files, so it is described here.

use std::ffi::c_void;
use windows::Win32::Media::DirectShow::IMediaSample;
use windows::Win32::Media::MediaFoundation::AM_MEDIA_TYPE;
use windows_core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Ref, interface};

pub const CLSID_SAMPLE_GRABBER: GUID = GUID::from_u128(0xc1f400a0_3f08_11d3_9f0b_006008039e37);
/// Takes pictures and throws them away. The grabber needs something behind it.
pub const CLSID_NULL_RENDERER: GUID = GUID::from_u128(0xc1f400a4_3f08_11d3_9f0b_006008039e37);

#[interface("6b652fff-11fe-4fce-92ad-0266b5d7c78f")]
pub unsafe trait ISampleGrabber: IUnknown {
    pub unsafe fn set_one_shot(&self, stops: BOOL) -> HRESULT;
    pub unsafe fn set_media_type(&self, only: *const AM_MEDIA_TYPE) -> HRESULT;
    pub unsafe fn get_connected_media_type(&self, found: *mut AM_MEDIA_TYPE) -> HRESULT;
    pub unsafe fn set_buffer_samples(&self, keeps: BOOL) -> HRESULT;
    pub unsafe fn get_current_buffer(&self, size: *mut i32, buffer: *mut i32) -> HRESULT;
    pub unsafe fn get_current_sample(&self, sample: *mut *mut c_void) -> HRESULT;
    pub unsafe fn set_callback(&self, callback: *mut c_void, which: i32) -> HRESULT;
}

#[interface("0579154a-2b53-4994-b0d0-e773148eff85")]
pub unsafe trait ISampleGrabberCB: IUnknown {
    pub unsafe fn sample(&self, time: f64, sample: Ref<IMediaSample>) -> HRESULT;
    pub unsafe fn buffer(&self, time: f64, buffer: *mut u8, length: i32) -> HRESULT;
}
