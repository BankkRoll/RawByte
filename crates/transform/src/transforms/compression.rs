//! gzip, zlib, raw deflate, Brotli and Zstandard.
//!
//! Decompressors hand over their output in small pieces, and [`Sink`] refuses the first piece that
//! goes over a limit. A decompression bomb therefore costs at most the limit, not its full size.

use std::io::{Read, Write};

use brotli::enc::BrotliEncoderParams;
use brotli_decompressor::{BrotliDecompressStream, BrotliResult, BrotliState, StandardAlloc};
use flate2::{
    Compression, Decompress, FlushDecompress, Status,
    bufread::MultiGzDecoder,
    write::{DeflateEncoder, GzEncoder, ZlibEncoder},
};
use ruzstd::{
    decoding::{
        StreamingDecoder,
        errors::{FrameDecoderError, ReadFrameHeaderError},
    },
    encoding::CompressionLevel,
};
use zeroize::Zeroizing;

use super::{Builtin, Outcome, builtin};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

const PIECE: usize = 32 * 1024;

/// Zstandard frames name the memory they need. Smaller output limits still allow 8 MiB, which
/// every decoder has to support, and nothing gets more than 128 MiB.
const ZSTD_WINDOW: std::ops::RangeInclusive<usize> = (8 << 20)..=(128 << 20);

const TRAILING: TransformError = TransformError::input("there is more data after the end");
const TRUNCATED: TransformError = TransformError::input("the compressed data ends too early");

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::Compression, summary)
    };
    let deflate_level = |definition: Definition| {
        definition.optional(
            "level",
            ParamKind::Integer { min: 0, max: 9 },
            6,
            "0 stores, 1 is fastest, 9 is smallest",
        )
    };
    vec![
        builtin(
            deflate_level(define("gzip_compress", "Compress with gzip"))
                .alias("gzip")
                .undone_by("gzip_decompress"),
            gzip_compress,
        ),
        builtin(
            define(
                "gzip_decompress",
                "Decompress gzip, including joined members",
            )
            .alias("gunzip")
            .accepts(Accepts::Format)
            .roughly_undone_by("gzip_compress"),
            gzip_decompress,
        ),
        builtin(
            deflate_level(define(
                "zlib_compress",
                "Compress with deflate in a zlib wrapper, as HTTP `deflate` does",
            ))
            .alias("zlib")
            .undone_by("zlib_decompress"),
            zlib_compress,
        ),
        builtin(
            define("zlib_decompress", "Decompress deflate in a zlib wrapper")
                .accepts(Accepts::Format)
                .roughly_undone_by("zlib_compress"),
            |_, input, output| inflate(true, input, output),
        ),
        builtin(
            deflate_level(define("deflate_compress", "Compress with raw deflate"))
                .alias("deflate")
                .undone_by("deflate_decompress"),
            deflate_compress,
        ),
        builtin(
            define("deflate_decompress", "Decompress raw deflate")
                .alias("inflate")
                .accepts(Accepts::Format)
                .roughly_undone_by("deflate_compress"),
            |_, input, output| inflate(false, input, output),
        ),
        builtin(
            define("brotli_compress", "Compress with Brotli")
                .alias("brotli")
                .undone_by("brotli_decompress")
                .optional(
                    "level",
                    ParamKind::Integer { min: 0, max: 11 },
                    5,
                    "0 is fastest, 11 is smallest",
                ),
            brotli_compress,
        ),
        builtin(
            define("brotli_decompress", "Decompress Brotli")
                .accepts(Accepts::Format)
                .roughly_undone_by("brotli_compress"),
            brotli_decompress,
        ),
        builtin(
            define("zstd_compress", "Compress with Zstandard")
                .alias("zstd")
                .undone_by("zstd_decompress"),
            zstd_compress,
        ),
        builtin(
            define(
                "zstd_decompress",
                "Decompress Zstandard, including joined frames",
            )
            .alias("unzstd")
            .accepts(Accepts::Format)
            .roughly_undone_by("zstd_compress"),
            zstd_decompress,
        ),
    ]
}

fn level(args: &Args<'_>) -> Result<Compression, TransformError> {
    let level = u32::try_from(args.integer("level")?)
        .map_err(|_| TransformError::parameter("level", "is outside the allowed range"))?;
    Ok(Compression::new(level))
}

/// Finishes work that wrote to `output` through [`Write`].
fn written<T>(result: &std::io::Result<T>, output: &mut Sink<'_>) -> Outcome {
    match result {
        Ok(_) => Ok(()),
        Err(_) => Err(output.take_failure(TransformError::input("the input cannot be compressed"))),
    }
}

/// Writes the input in pieces, so that cancelling and limits take effect along the way.
fn feed(input: &[u8], encoder: &mut impl Write) -> std::io::Result<()> {
    input
        .chunks(PIECE)
        .try_for_each(|piece| encoder.write_all(piece))
}

fn gzip_compress(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let level = level(args)?;
    let result = {
        // The header holds no time or file name, so equal input gives equal output.
        let mut encoder = GzEncoder::new(&mut *output, level);
        feed(input, &mut encoder).and_then(|()| encoder.try_finish())
    };
    written(&result, output)
}

fn zlib_compress(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let level = level(args)?;
    let result = {
        let mut encoder = ZlibEncoder::new(&mut *output, level);
        feed(input, &mut encoder).and_then(|()| encoder.try_finish())
    };
    written(&result, output)
}

fn deflate_compress(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    deflate(level(args)?, input, output)
}

pub(super) fn deflate(level: Compression, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let result = {
        let mut encoder = DeflateEncoder::new(&mut *output, level);
        feed(input, &mut encoder).and_then(|()| encoder.try_finish())
    };
    written(&result, output)
}

/// Copies decompressed data piece by piece.
fn drain(
    mut reader: impl Read,
    invalid: &'static str,
    output: &mut Sink<'_>,
) -> Result<(), TransformError> {
    let mut piece = Zeroizing::new(vec![0; PIECE]);
    loop {
        output.budget().check_cancelled()?;
        let length = reader.read(&mut piece).map_err(|error| {
            if error.kind() == std::io::ErrorKind::UnexpectedEof {
                TRUNCATED
            } else {
                TransformError::input(invalid)
            }
        })?;
        if length == 0 {
            return Ok(());
        }
        output.put(piece.get(..length).unwrap_or_default())?;
    }
}

fn gzip_decompress(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    output.limit_expansion(input.len());
    if input.is_empty() {
        return Err(TRUNCATED);
    }
    drain(
        MultiGzDecoder::new(input),
        "the input is not valid gzip",
        output,
    )
}

// NOTE: the readers in flate2 report truncated deflate data as a normal end, so this drives the
// decompressor directly.
pub(super) fn inflate(zlib: bool, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    output.limit_expansion(input.len());
    let mut state = Decompress::new(zlib);
    let mut piece = Zeroizing::new(vec![0; PIECE]);
    let position = |total: u64| usize::try_from(total).unwrap_or(usize::MAX);
    loop {
        output.budget().check_cancelled()?;
        let before = (state.total_in(), state.total_out());
        let rest = input.get(position(before.0)..).unwrap_or_default();
        let status = state
            .decompress(rest, &mut piece, FlushDecompress::None)
            .map_err(|_| {
                TransformError::input_at(
                    "the input is not valid deflate data",
                    position(state.total_in()),
                )
            })?;
        let length = position(state.total_out().saturating_sub(before.1));
        output.put(piece.get(..length).unwrap_or_default())?;
        if status == Status::StreamEnd {
            return if position(state.total_in()) == input.len() {
                Ok(())
            } else {
                Err(TRAILING)
            };
        }
        if before == (state.total_in(), state.total_out()) {
            return Err(TRUNCATED);
        }
    }
}

fn brotli_compress(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let params = BrotliEncoderParams {
        quality: i32::try_from(args.integer("level")?).unwrap_or(5),
        size_hint: input.len(),
        ..BrotliEncoderParams::default()
    };
    let mut rest = input;
    let result = brotli::BrotliCompress(&mut rest, output, &params);
    written(&result, output)
}

fn brotli_decompress(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    output.limit_expansion(input.len());
    // SECURITY: the ordinary constructor accepts a nonstandard variant in which a few bytes can
    // request a window of 1 GiB. The strict one stops at 16 MiB.
    let mut state = BrotliState::new_strict(
        StandardAlloc::default(),
        StandardAlloc::default(),
        StandardAlloc::default(),
    );
    let mut piece = Zeroizing::new(vec![0; PIECE]);
    let mut available_in = input.len();
    let mut read = 0;
    let mut total = 0;
    loop {
        output.budget().check_cancelled()?;
        let mut available_out = piece.len();
        let mut length = 0;
        let result = BrotliDecompressStream(
            &mut available_in,
            &mut read,
            input,
            &mut available_out,
            &mut length,
            &mut piece,
            &mut total,
            &mut state,
        );
        output.put(piece.get(..length).unwrap_or_default())?;
        match result {
            BrotliResult::NeedsMoreOutput => {}
            BrotliResult::NeedsMoreInput => return Err(TRUNCATED),
            BrotliResult::ResultFailure => {
                return Err(TransformError::input("the input is not valid Brotli"));
            }
            BrotliResult::ResultSuccess if read == input.len() => return Ok(()),
            BrotliResult::ResultSuccess => return Err(TRAILING),
        }
    }
}

fn zstd_compress(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    // The encoder cannot report a failed write, so it writes to a buffer that never fails. Its
    // size is bounded by the input, because blocks that do not shrink are stored.
    let compressed = Zeroizing::new(ruzstd::encoding::compress_to_vec(
        input,
        CompressionLevel::Fastest,
    ));
    output.put(&compressed)
}

fn zstd_decompress(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    const INVALID: &str = "the input is not valid Zstandard";
    output.limit_expansion(input.len());
    if input.is_empty() {
        return Err(TRUNCATED);
    }
    let window = output
        .budget()
        .limits()
        .max_output
        .clamp(*ZSTD_WINDOW.start(), *ZSTD_WINDOW.end());
    let window = u64::try_from(window).unwrap_or(u64::MAX);
    let mut rest = input;
    while !rest.is_empty() {
        match StreamingDecoder::new_with_max_window_size(&mut rest, window) {
            Ok(mut decoder) => {
                drain(&mut decoder, INVALID, output)?;
                // The decoder computes the checksum but leaves comparing it to the caller.
                let frame = decoder.into_frame_decoder();
                let stored = frame.get_checksum_from_data();
                if stored.is_some() && stored != frame.get_calculated_checksum() {
                    return Err(TransformError::input(
                        "the Zstandard checksum does not match",
                    ));
                }
            }
            Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame {
                length,
                ..
            })) => {
                rest = usize::try_from(length)
                    .ok()
                    .and_then(|length| rest.get(length..))
                    .ok_or(TRUNCATED)?;
            }
            Err(FrameDecoderError::WindowSizeTooBig { .. }) => {
                return Err(TransformError::input(
                    "the Zstandard frame asks for too much memory",
                ));
            }
            Err(_) => return Err(TransformError::input(INVALID)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use flate2::{Compress, Compression, FlushCompress, write::GzEncoder};

    use super::{brotli_decompress, gzip_decompress, inflate, zstd_decompress};
    use crate::{Args, Budget, Limits, Sink, TransformError};

    const MIB: usize = 1 << 20;

    fn limits() -> Limits {
        Limits {
            max_output: 4 * MIB,
            max_ratio: usize::MAX,
            ..Limits::default()
        }
    }

    fn assert_stops_at_the_limit(
        bomb: &[u8],
        decompress: impl Fn(&[u8], &mut Sink<'_>) -> Result<(), TransformError>,
    ) {
        let mut sink = Sink::new(Budget::new(limits()));
        assert_eq!(
            decompress(bomb, &mut sink),
            Err(TransformError::OutputTooLarge { limit: 4 * MIB })
        );
        assert!(sink.capacity() <= 4 * MIB, "reserved {}", sink.capacity());
    }

    /// Raw deflate data of `copies` MiB of zeros. Every full flush ends on a byte and forgets the
    /// past, so one compressed MiB can simply be repeated.
    fn deflate_bomb(copies: usize) -> Vec<u8> {
        let mut state = Compress::new(Compression::best(), false);
        let mut unit = Vec::with_capacity(MIB);
        state
            .compress_vec(&vec![0; MIB], &mut unit, FlushCompress::Full)
            .unwrap();
        assert!(unit.len() < 2048);
        unit.repeat(copies)
    }

    #[test]
    fn a_deflate_bomb_of_ten_gigabytes_stops_early() {
        let bomb = deflate_bomb(10_000);
        assert_stops_at_the_limit(&bomb, |input, sink| inflate(false, input, sink));
    }

    #[test]
    fn a_gzip_bomb_stops_early() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&vec![0; 16 * MIB]).unwrap();
        let bomb = encoder.finish().unwrap().repeat(1000);
        assert_stops_at_the_limit(&bomb, |input, sink| {
            gzip_decompress(&Args::new(&[], Vec::new()), input, sink)
        });
    }

    #[test]
    fn a_zstandard_bomb_stops_early() {
        // One frame with an 8 MiB window, then blocks that each repeat one byte 128 KiB times.
        let mut bomb = vec![0x28, 0xb5, 0x2f, 0xfd, 0x00, 13 << 3];
        let size: u32 = 128 * 1024;
        let header = (size << 3 | 1 << 1).to_le_bytes();
        for _ in 0..80_000 {
            bomb.extend_from_slice(&header[..3]);
            bomb.push(0);
        }
        assert_stops_at_the_limit(&bomb, |input, sink| {
            zstd_decompress(&Args::new(&[], Vec::new()), input, sink)
        });
    }

    #[test]
    fn a_brotli_bomb_stops_early() {
        let mut zeros = std::io::repeat(0).take(256 << 20);
        let mut bomb = Vec::new();
        let params = brotli::enc::BrotliEncoderParams {
            quality: 5,
            ..Default::default()
        };
        brotli::BrotliCompress(&mut zeros, &mut bomb, &params).unwrap();
        assert!(bomb.len() < MIB, "{}", bomb.len());
        assert_stops_at_the_limit(&bomb, |input, sink| {
            brotli_decompress(&Args::new(&[], Vec::new()), input, sink)
        });
    }

    #[test]
    fn brotli_refuses_the_large_window_variant() {
        // 0x11 announces a large window, and the next byte asks for 2^30 bytes.
        let mut sink = Sink::new(Budget::new(limits()));
        let result = brotli_decompress(
            &Args::new(&[], Vec::new()),
            &[0x11, 30, 0, 0, 0, 0],
            &mut sink,
        );
        assert_eq!(
            result,
            Err(TransformError::input("the input is not valid Brotli"))
        );
    }

    #[test]
    fn zstandard_refuses_a_huge_window() {
        // Window descriptor for 2^(10 + 31) bytes.
        let frame = [0x28, 0xb5, 0x2f, 0xfd, 0x00, 31 << 3, 0x01, 0x00, 0x00];
        let mut sink = Sink::new(Budget::new(limits()));
        assert_eq!(
            zstd_decompress(&Args::new(&[], Vec::new()), &frame, &mut sink),
            Err(TransformError::input(
                "the Zstandard frame asks for too much memory"
            ))
        );
    }

    #[test]
    fn the_ratio_stops_a_bomb_below_the_size_limit() {
        let bomb = deflate_bomb(64);
        let mut sink = Sink::new(Budget::new(Limits {
            max_ratio: 100,
            ..Limits::default()
        }));
        assert_eq!(
            inflate(false, &bomb, &mut sink),
            Err(TransformError::ExpandsTooMuch { ratio: 100 })
        );
        assert!(sink.capacity() <= bomb.len() * 100);
    }
}
