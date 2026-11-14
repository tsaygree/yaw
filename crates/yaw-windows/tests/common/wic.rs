//! Test-only WIC and COM helpers: pictures generated with Windows' own encoders, tiny synthetic
//! files, an independent decoder for the PNG bytes under test, the WebP decoder probe and the COM
//! apartment checks. No test lives here, and nothing here calls the code under test.
//!
//! Every target that includes this module uses only part of it.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use windows::Win32::Foundation::{
    GENERIC_WRITE, RPC_E_CHANGED_MODE, S_FALSE, S_OK, WINCODEC_ERR_COMPONENTINITIALIZEFAILURE,
    WINCODEC_ERR_COMPONENTNOTFOUND,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_ContainerFormatTiff, GUID_ContainerFormatWebp, GUID_ContainerFormatWmp, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat128bppRGBAFloat, IWICBitmapFrameEncode,
    IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows::core::{GUID, HRESULT, HSTRING};

/// A one-pixel lossless WebP (34 bytes): a RIFF header ("RIFF", size 26, "WEBP"), then one "VP8L"
/// chunk of 13 bytes holding a lossless bitstream for a 1x1 picture, padded to an even length.
pub const WEBP_1X1: [u8; 34] = [
    0x52, 0x49, 0x46, 0x46, 0x1a, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x4c, 0x0d,
    0x00, 0x00, 0x00, 0x2f, 0x00, 0x00, 0x00, 0x10, 0x07, 0x10, 0x11, 0x11, 0x88, 0x88, 0xfe, 0x07, 0x00,
];

/// A one-pixel red GIF (35 bytes): "GIF87a", a 1x1 screen with a two-entry global color table
/// (red, black), one 1x1 image whose LZW data (minimum code size 2: clear, index 0, end) selects
/// red, and the trailer.
pub const GIF_1X1_RED: [u8; 35] = [
    0x47, 0x49, 0x46, 0x38, 0x37, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00,
    0x3b,
];

/// The GIF's red as 32bppBGRA.
pub const GIF_RED_BGRA: [u8; 4] = [0x00, 0x00, 0xff, 0xff];

/// A small SVG document: text, not a raster container.
pub const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\">\
<rect width=\"4\" height=\"4\" fill=\"#c08030\"/></svg>\n";

/// A JPEG start-of-image marker followed by bytes that are no JPEG segment.
pub const BAD_JPEG: &[u8] = b"\xff\xd8\xff\x00not a jpeg segment, only text after the start marker";

/// The PNG file signature.
pub const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// One frame to encode: its size, the pixel format given to the encoder, and the pixel rows.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub format: GUID,
    pub stride: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    /// A solid 32bppBGRA frame.
    pub fn bgra(width: u32, height: u32, color: [u8; 4]) -> Self {
        let pixels = color.repeat((width * height) as usize);
        Self {
            width,
            height,
            format: GUID_WICPixelFormat32bppBGRA,
            stride: width * 4,
            pixels,
        }
    }

    /// A solid 24bppBGR frame, with rows padded to four bytes.
    pub fn bgr(width: u32, height: u32, color: [u8; 3]) -> Self {
        let stride = (width * 3).div_ceil(4) * 4;
        let mut row = color.repeat(width as usize);
        row.resize(stride as usize, 0);
        Self {
            width,
            height,
            format: GUID_WICPixelFormat24bppBGR,
            stride,
            pixels: row.repeat(height as usize),
        }
    }

    /// A solid scRGB 128bppRGBAFloat frame: red 2.0 and green 1.5 lie above SDR white, blue 0.25,
    /// alpha 1.
    pub fn scrgb(width: u32, height: u32) -> Self {
        let pixel: Vec<u8> = [2.0f32, 1.5, 0.25, 1.0]
            .iter()
            .flat_map(|channel| channel.to_le_bytes())
            .collect();
        Self {
            width,
            height,
            format: GUID_WICPixelFormat128bppRGBAFloat,
            stride: width * 16,
            pixels: pixel.repeat((width * height) as usize),
        }
    }
}

/// Owns one successful CoInitializeEx on this thread and balances it when dropped.
pub struct ComInit {
    pub result: HRESULT,
}

impl ComInit {
    /// Initialize COM on this thread in the given mode, keeping the result.
    pub fn new(mode: COINIT) -> Self {
        let result = unsafe { CoInitializeEx(None, mode) };
        Self { result }
    }
}

impl Drop for ComInit {
    fn drop(&mut self) {
        if self.result.is_ok() {
            unsafe { CoUninitialize() };
        }
    }
}

/// Run `body` with a fresh WIC factory, on this thread in the multithreaded apartment. COM is
/// released again before this returns.
pub fn with_factory<T>(body: impl FnOnce(&IWICImagingFactory) -> T) -> T {
    let com = ComInit::new(COINIT_MULTITHREADED);
    assert!(com.result.is_ok(), "test COM initialization: {:?}", com.result);
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let result = body(&factory);
    drop(factory);
    drop(com);
    result
}

/// Encode `frames` into a new file at `path` with the WIC encoder of `container`. Each frame's pixel
/// format must be accepted unchanged by the encoder.
pub fn encode(path: &Path, container: GUID, frames: &[Frame]) {
    with_factory(|factory| unsafe {
        let stream = factory.CreateStream().unwrap();
        stream
            .InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)
            .unwrap();
        let encoder = factory.CreateEncoder(&container, std::ptr::null()).unwrap();
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
        for frame in frames {
            let mut encode: Option<IWICBitmapFrameEncode> = None;
            let mut options: Option<IPropertyBag2> = None;
            encoder.CreateNewFrame(&mut encode, &mut options).unwrap();
            let encode = encode.unwrap();
            encode.Initialize(options.as_ref()).unwrap();
            encode.SetSize(frame.width, frame.height).unwrap();
            let mut format = frame.format;
            encode.SetPixelFormat(&mut format).unwrap();
            assert_eq!(
                format, frame.format,
                "the encoder keeps the requested pixel format"
            );
            encode
                .WritePixels(frame.height, frame.stride, &frame.pixels)
                .unwrap();
            encode.Commit().unwrap();
        }
        encoder.Commit().unwrap();
    });
}

/// Write a solid PNG of the given size and BGRA color.
pub fn png(path: &Path, width: u32, height: u32, color: [u8; 4]) {
    encode(
        path,
        GUID_ContainerFormatPng,
        &[Frame::bgra(width, height, color)],
    );
}

/// Write a solid JPEG of the given size.
pub fn jpeg(path: &Path, width: u32, height: u32) {
    encode(
        path,
        GUID_ContainerFormatJpeg,
        &[Frame::bgr(width, height, [0x30, 0x80, 0xc0])],
    );
}

/// Write a solid BMP of the given size.
pub fn bmp(path: &Path, width: u32, height: u32) {
    encode(
        path,
        GUID_ContainerFormatBmp,
        &[Frame::bgr(width, height, [0x30, 0x80, 0xc0])],
    );
}

/// Write a TIFF with one solid BGRA frame per entry.
pub fn tiff(path: &Path, frames: &[(u32, u32, [u8; 4])]) {
    let frames: Vec<Frame> = frames
        .iter()
        .map(|&(width, height, color)| Frame::bgra(width, height, color))
        .collect();
    encode(path, GUID_ContainerFormatTiff, &frames);
}

/// Write a solid scRGB float JPEG XR (WMP container) of the given size.
pub fn jpeg_xr(path: &Path, width: u32, height: u32) {
    encode(path, GUID_ContainerFormatWmp, &[Frame::scrgb(width, height)]);
}

/// An ICO file holding one PNG image: a six-byte header (reserved, type 1 = icon, one image) and a
/// sixteen-byte directory entry (size, no palette, one plane, 32 bits, byte count, offset 22).
pub fn ico_wrapping(png: &[u8], width: u8, height: u8) -> Vec<u8> {
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend([width, height, 0, 0]);
    ico.extend(1u16.to_le_bytes());
    ico.extend(32u16.to_le_bytes());
    ico.extend(u32::try_from(png.len()).unwrap().to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend_from_slice(png);
    ico
}

/// What the test-side decoder reads from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub container: GUID,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub pixel_format: GUID,
}

/// Decode a fixture's header and first frame with the test's own WIC factory.
pub fn inspect(path: &Path) -> FileInfo {
    with_factory(|factory| unsafe {
        let decoder = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .unwrap();
        let frame = decoder.GetFrame(0).unwrap();
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).unwrap();
        FileInfo {
            container: decoder.GetContainerFormat().unwrap(),
            frames: decoder.GetFrameCount().unwrap(),
            width,
            height,
            pixel_format: frame.GetPixelFormat().unwrap(),
        }
    })
}

/// A decoded picture: its container, size and 32bppBGRA pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub container: GUID,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Decoded {
    /// Whether every pixel has this BGRA color.
    pub fn is_solid(&self, color: [u8; 4]) -> bool {
        !self.bgra.is_empty() && self.bgra.chunks(4).all(|pixel| pixel == color)
    }
}

/// Decode bytes held in memory (for example a returned thumbnail) with the test's own WIC
/// factory, independently of the code under test. The bytes stay borrowed while WIC reads them.
pub fn decode(bytes: &[u8]) -> Decoded {
    with_factory(|factory| unsafe {
        let stream = factory.CreateStream().unwrap();
        stream.InitializeFromMemory(bytes).unwrap();
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .unwrap();
        let frame = decoder.GetFrame(0).unwrap();
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).unwrap();
        let converter = factory.CreateFormatConverter().unwrap();
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .unwrap();
        let mut bgra = vec![0; (width * height * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), width * 4, &mut bgra)
            .unwrap();
        Decoded {
            container: decoder.GetContainerFormat().unwrap(),
            width,
            height,
            bgra,
        }
    })
}

/// Assert that `bytes` are a complete PNG and decode them independently.
pub fn decode_png(bytes: &[u8]) -> Decoded {
    assert!(
        bytes.starts_with(&PNG_SIGNATURE),
        "the bytes start with the PNG signature"
    );
    let decoded = decode(bytes);
    assert_eq!(decoded.container, GUID_ContainerFormatPng, "the bytes hold a PNG");
    decoded
}

/// What the test's own WIC factory finds when it asks for a WebP decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebpDecoder {
    /// A WebP decoder is installed and starts.
    Present,
    /// No WebP decoder is installed (WINCODEC_ERR_COMPONENTNOTFOUND).
    Absent,
    /// A WebP decoder is registered but fails to start (WINCODEC_ERR_COMPONENTINITIALIZEFAILURE), as
    /// on some Windows installations and in restricted processes.
    FailsToStart,
}

/// Ask Windows for a WebP decoder through the test's own factory, independently of the code under
/// test: success is Present, COMPONENTNOTFOUND is Absent, COMPONENTINITIALIZEFAILURE is FailsToStart,
/// and any other error fails the test.
#[allow(clippy::print_stdout)]
pub fn webp_decoder_state() -> WebpDecoder {
    let state = with_factory(|factory| {
        match unsafe { factory.CreateDecoder(&GUID_ContainerFormatWebp, std::ptr::null()) } {
            Ok(_) => WebpDecoder::Present,
            Err(error) if error.code() == WINCODEC_ERR_COMPONENTNOTFOUND => WebpDecoder::Absent,
            Err(error) if error.code() == WINCODEC_ERR_COMPONENTINITIALIZEFAILURE => {
                WebpDecoder::FailsToStart
            }
            Err(error) => panic!("unexpected WebP decoder probe result: {:?}", error.code()),
        }
    });
    println!("WebP WIC decoder: {state:?}");
    state
}

/// How a measured thread has COM when the code under test is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// COM is not initialized.
    Uninitialized,
    /// The thread is in the multithreaded apartment.
    Multithreaded,
    /// The thread is in a single-threaded apartment.
    SingleThreaded,
}

/// For each caller apartment, on its own fresh thread: run `success` and then `failure` (each
/// asserts its own result), and after each one check that COM on the thread is exactly as the
/// caller left it. With a caller-owned apartment, the caller then uninitializes once and the
/// opposite mode must initialize with S_OK, which shows no leaked initialization.
pub fn assert_com_kept_in_every_apartment(
    success: Arc<dyn Fn() + Send + Sync>,
    failure: Arc<dyn Fn() + Send + Sync>,
) {
    for caller in [
        Caller::Uninitialized,
        Caller::Multithreaded,
        Caller::SingleThreaded,
    ] {
        let (success, failure) = (success.clone(), failure.clone());
        let thread = std::thread::spawn(move || run_caller(caller, &*success, &*failure));
        if let Err(panic) = thread.join() {
            std::panic::resume_unwind(panic);
        }
    }
}

fn run_caller(caller: Caller, success: &dyn Fn(), failure: &dyn Fn()) {
    match caller {
        Caller::Uninitialized => {
            success();
            expect_uninitialized(caller);
            failure();
            expect_uninitialized(caller);
        }
        Caller::Multithreaded | Caller::SingleThreaded => {
            let (own, opposite) = if caller == Caller::Multithreaded {
                (COINIT_MULTITHREADED, COINIT_APARTMENTTHREADED)
            } else {
                (COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED)
            };
            let original = ComInit::new(own);
            assert_eq!(
                original.result, S_OK,
                "{caller:?}: the caller's own initialization"
            );
            success();
            expect_caller_apartment(caller, own, opposite);
            failure();
            expect_caller_apartment(caller, own, opposite);
            drop(original);
            let switched = ComInit::new(opposite);
            assert_eq!(
                switched.result, S_OK,
                "{caller:?}: after the caller's one uninitialization COM is gone from the thread"
            );
        }
    }
}

fn expect_uninitialized(caller: Caller) {
    let probe = ComInit::new(COINIT_APARTMENTTHREADED);
    assert_eq!(probe.result, S_OK, "{caller:?}: COM is still uninitialized");
}

fn expect_caller_apartment(caller: Caller, own: COINIT, opposite: COINIT) {
    let same = ComInit::new(own);
    assert_eq!(
        same.result, S_FALSE,
        "{caller:?}: the caller's apartment is still there"
    );
    drop(same);
    let other = ComInit::new(opposite);
    assert_eq!(
        other.result, RPC_E_CHANGED_MODE,
        "{caller:?}: the caller's apartment mode is unchanged"
    );
}
