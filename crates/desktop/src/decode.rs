//! FFmpeg decodes: the video in the graphics card if it can (D3D11VA in Windows, VideoToolbox in
//! macOS, VA-API or NVDEC in Linux), and the sound. From glidedesk, of the same author.

use std::ffi::c_void;
use std::ptr;

use camgrove_core::VideoCodec;
use ffmpeg_sys_next as ff;

use crate::paint::Picture;

#[cfg(windows)]
const CARDS: &[(ff::AVHWDeviceType, ff::AVPixelFormat)] =
    &[(ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA, ff::AVPixelFormat::AV_PIX_FMT_D3D11)];
#[cfg(target_os = "macos")]
const CARDS: &[(ff::AVHWDeviceType, ff::AVPixelFormat)] =
    &[(ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX, ff::AVPixelFormat::AV_PIX_FMT_VIDEOTOOLBOX)];
#[cfg(not(any(windows, target_os = "macos")))]
const CARDS: &[(ff::AVHWDeviceType, ff::AVPixelFormat)] = &[
    (ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI, ff::AVPixelFormat::AV_PIX_FMT_VAAPI),
    (ff::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA, ff::AVPixelFormat::AV_PIX_FMT_CUDA),
];

/// What FFmpeg has open.
struct Codec {
    context: *mut ff::AVCodecContext,
    packet: *mut ff::AVPacket,
    frame: *mut ff::AVFrame,
}

// SAFETY: FFmpeg does not mind which thread uses them, if it is only one at a time.
unsafe impl Send for Codec {}

/// The format of the card (kept in `opaque`) if it is offered; if not, the first that is in memory.
unsafe extern "C" fn choose(context: *mut ff::AVCodecContext, offered: *const ff::AVPixelFormat) -> ff::AVPixelFormat {
    // SAFETY: FFmpeg gives its context and a list that ends in NONE.
    unsafe {
        let wanted = (*context).opaque as usize as i32;
        let mut at = offered;
        let mut plain = ff::AVPixelFormat::AV_PIX_FMT_NONE;
        while *at != ff::AVPixelFormat::AV_PIX_FMT_NONE {
            if *at as i32 == wanted {
                return *at;
            }
            let about = ff::av_pix_fmt_desc_get(*at);
            let card = !about.is_null() && (*about).flags & u64::from(ff::AV_PIX_FMT_FLAG_HWACCEL as u32) != 0;
            if plain == ff::AVPixelFormat::AV_PIX_FMT_NONE && !card {
                plain = *at;
            }
            at = at.add(1);
        }
        plain
    }
}

impl Codec {
    fn new(id: ff::AVCodecID) -> Option<Self> {
        // SAFETY: what is created is freed in Drop, also if something of it is null.
        unsafe {
            let codec = ff::avcodec_find_decoder(id);
            if codec.is_null() {
                return None;
            }
            let this = Self {
                context: ff::avcodec_alloc_context3(codec),
                packet: ff::av_packet_alloc(),
                frame: ff::av_frame_alloc(),
            };
            let good = !this.context.is_null() && !this.packet.is_null() && !this.frame.is_null();
            good.then_some(this)
        }
    }

    /// Whether it opened.
    fn open(&mut self) -> bool {
        // SAFETY: the context is good and was not opened before.
        unsafe { ff::avcodec_open2(self.context, ptr::null(), ptr::null_mut()) >= 0 }
    }

    /// Puts something in, and gives each thing that comes out. False if it could not be decoded.
    fn decode(&mut self, data: &[u8], mut each: impl FnMut(&ff::AVFrame)) -> bool {
        // SAFETY: FFmpeg copies the data, which is not used after `send`; the frames are ours.
        unsafe {
            (*self.packet).data = data.as_ptr().cast_mut();
            (*self.packet).size = data.len() as i32;
            let sent = ff::avcodec_send_packet(self.context, self.packet);
            (*self.packet).data = ptr::null_mut();
            (*self.packet).size = 0;
            while ff::avcodec_receive_frame(self.context, self.frame) >= 0 {
                each(&*self.frame);
                ff::av_frame_unref(self.frame);
            }
            sent >= 0
        }
    }
}

impl Drop for Codec {
    fn drop(&mut self) {
        // SAFETY: each is ours, or null.
        unsafe {
            ff::avcodec_free_context(&mut self.context);
            ff::av_packet_free(&mut self.packet);
            ff::av_frame_free(&mut self.frame);
        }
    }
}

/// Decodes the video of a camera.
pub struct Video {
    pub codec: VideoCodec,
    inside: Codec,
}

impl Video {
    pub fn new(codec: VideoCodec) -> Option<Self> {
        let mut inside = Codec::new(match codec {
            VideoCodec::H264 => ff::AVCodecID::AV_CODEC_ID_H264,
            VideoCodec::H265 => ff::AVCodecID::AV_CODEC_ID_HEVC,
        })?;
        // SAFETY: the context is ours and is not open yet.
        unsafe {
            let c = &mut *inside.context;
            c.flags |= ff::AV_CODEC_FLAG_LOW_DELAY as i32;
            // More threads would keep pictures inside.
            c.thread_type = ff::FF_THREAD_SLICE as _;
            c.opaque = usize::MAX as *mut c_void;
            c.get_format = Some(choose);
            for &(card, format) in CARDS {
                let device = &mut c.hw_device_ctx;
                if ff::av_hwdevice_ctx_create(device, card, ptr::null(), ptr::null_mut(), 0) >= 0 {
                    c.opaque = format as i32 as usize as *mut c_void;
                    c.thread_count = 1;
                    break;
                }
            }
        }
        inside.open().then_some(Self { codec, inside })
    }

    /// The last picture that came out, if any. An error if it could not decode it.
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Picture>, ()> {
        let mut last = None;
        let good = self.inside.decode(data, |frame| last = picture(frame).or(last.take()));
        if good { Ok(last) } else { Err(()) }
    }
}

/// A picture in memory: brightness, and the colours at half size.
fn picture(frame: &ff::AVFrame) -> Option<Picture> {
    if frame.hw_frames_ctx.is_null() {
        return copy(frame);
    }
    // SAFETY: the frame of the card is good, and the one in memory is freed here.
    unsafe {
        let mut plain = ff::av_frame_alloc();
        let copied = !plain.is_null() && ff::av_hwframe_transfer_data(plain, frame, 0) >= 0;
        let picture = if copied { copy(&*plain) } else { None };
        ff::av_frame_free(&mut plain);
        picture
    }
}

fn copy(f: &ff::AVFrame) -> Option<Picture> {
    use ff::AVPixelFormat as P;
    let (w, h) = (usize::try_from(f.width).ok()?, usize::try_from(f.height).ok()?);
    let (half_w, half_h) = (w.div_ceil(2), h.div_ceil(2));
    let rows = |i: usize, width: usize, rows: usize| {
        let stride = usize::try_from(f.linesize[i]).ok().filter(|s| *s >= width)?;
        // SAFETY: each plane has `rows` lines of `stride` bytes; the last one has at least `width`.
        let all = unsafe { std::slice::from_raw_parts(f.data[i], stride * (rows - 1) + width) };
        Some(all.chunks(stride).flat_map(move |r| &r[..width]).copied())
    };
    if w == 0 || h == 0 {
        return None;
    }
    let y = rows(0, w, h)?.collect();
    let is = |p: P| f.format == p as i32;
    let uv = if is(P::AV_PIX_FMT_NV12) {
        rows(1, half_w * 2, half_h)?.collect()
    } else if is(P::AV_PIX_FMT_YUV420P) || is(P::AV_PIX_FMT_YUVJ420P) {
        rows(1, half_w, half_h)?.zip(rows(2, half_w, half_h)?).flat_map(|(u, v)| [u, v]).collect()
    } else {
        return None;
    };
    let full = is(P::AV_PIX_FMT_YUVJ420P) || f.color_range == ff::AVColorRange::AVCOL_RANGE_JPEG;
    Some(Picture { size: (w as u32, h as u32), y, uv, full })
}

/// Decodes the AAC of a camera.
pub struct Aac(Codec);

impl Aac {
    pub fn new() -> Option<Self> {
        let mut codec = Codec::new(ff::AVCodecID::AV_CODEC_ID_AAC)?;
        codec.open().then_some(Self(codec))
    }

    /// The first channel, and its samples per second.
    pub fn decode(&mut self, adts: &[u8]) -> Option<(Vec<f32>, u32)> {
        let mut out: Option<(Vec<f32>, u32)> = None;
        self.0.decode(adts, |f| {
            if f.format == ff::AVSampleFormat::AV_SAMPLE_FMT_FLTP as i32 && f.nb_samples > 0 {
                // SAFETY: that format has a plane of floats for each channel.
                let samples = unsafe { std::slice::from_raw_parts(f.data[0].cast::<f32>(), f.nb_samples as usize) };
                out.get_or_insert((Vec::new(), f.sample_rate as u32)).0.extend_from_slice(samples);
            }
        });
        out
    }
}
