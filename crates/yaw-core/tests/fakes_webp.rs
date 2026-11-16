#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! `PictureFolder::webp_decoder` on the fake (DESIGN.md §4.1, §6.3): it answers Works until a test
//! sets another answer with the unlogged `set_webp_decoder`, which every clone sees. Each query is
//! logged first, so a scripted failure of `Op::WebpDecoder` is consumed before the stored answer.
//!
//! The new API is named inside each test. No paths, no disk, no desktop.

use yaw_core::fakes::{CallLog, FakePictureFolder};
use yaw_core::interfaces::{Failure, FailureCause, PictureFolder};

#[test]
fn fake_webp_decoder_answers_works_by_default_and_logs() {
    use yaw_core::fakes::{Call, Op};
    use yaw_core::interfaces::WebpDecoder;

    let log = CallLog::new();
    let mut fake = FakePictureFolder::new(&log);
    let folder: &mut dyn PictureFolder = &mut fake;
    assert_eq!(folder.webp_decoder(), Ok(WebpDecoder::Works));
    assert_eq!(log.calls(), vec![Call::WebpDecoder]);
    assert_eq!(Call::WebpDecoder.op(), Op::WebpDecoder);
}

#[test]
fn clones_see_the_set_answer_and_helpers_are_unlogged() {
    use yaw_core::fakes::Call;
    use yaw_core::interfaces::WebpDecoder;

    let log = CallLog::new();
    let mut original = FakePictureFolder::new(&log);
    let clone = original.clone();
    let lasting = Failure::lasting(FailureCause::Other);

    clone.set_webp_decoder(Ok(WebpDecoder::Missing));
    assert_eq!(log.calls(), Vec::<Call>::new(), "set_webp_decoder is not logged");
    assert_eq!(original.webp_decoder(), Ok(WebpDecoder::Missing));

    clone.set_webp_decoder(Err(lasting));
    assert_eq!(log.calls(), vec![Call::WebpDecoder], "only the query is logged");
    assert_eq!(original.webp_decoder(), Err(lasting));
    assert_eq!(log.calls(), vec![Call::WebpDecoder, Call::WebpDecoder]);

    // Both setters before any query: nothing is logged.
    let log = CallLog::new();
    let fake = FakePictureFolder::new(&log);
    fake.set_webp_decoder(Ok(WebpDecoder::Missing));
    fake.set_webp_decoder(Err(lasting));
    assert_eq!(log.calls(), Vec::<Call>::new());
}

#[test]
fn scripted_failure_is_consumed_before_the_stored_answer() {
    use yaw_core::fakes::{Call, Op};
    use yaw_core::interfaces::WebpDecoder;

    let log = CallLog::new();
    let mut fake = FakePictureFolder::new(&log);
    fake.set_webp_decoder(Ok(WebpDecoder::FailsToStart));
    let not_ready = Failure::short_lived(FailureCause::NotReady);
    log.fail_next(Op::WebpDecoder, not_ready);

    assert_eq!(fake.webp_decoder(), Err(not_ready));
    assert_eq!(fake.webp_decoder(), Ok(WebpDecoder::FailsToStart));
    assert_eq!(log.calls(), vec![Call::WebpDecoder, Call::WebpDecoder]);
}
