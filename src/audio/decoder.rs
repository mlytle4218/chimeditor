use std::error::Error;
use std::fs::File;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

use crate::logger;

pub fn decode_to_disk(
    filename: &str,
    cache_path: &str,
    sample_rate: u32,
    channels: usize,
) -> Result<u64, Box<dyn Error>> {

    logger::log(&format!("FFmpeg: decoding audio from '{}'...", filename));
    logger::log(&format!(
        "FFmpeg target format: sample_rate={} Hz, channels={}",
        sample_rate, channels
    ));

    let rate = sample_rate.to_string();
    let channel_count = channels.to_string();

    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v", "error",
            "-i", filename,
            "-map", "0:a:0",
            "-vn",
            "-ac", &channel_count,
            "-ar", &rate,
            "-c:a", "pcm_s16le",
            "-f", "s16le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut stdout = child.stdout.take().unwrap();
    let mut cache = File::create(cache_path)?;

    let mut buffer = vec![0u8; 1024 * 1024];

    let write_result: Result<(), std::io::Error> = (|| {
        loop {
            let count = stdout.read(&mut buffer)?;

            if count == 0 {
                break;
            }

            cache.write_all(&buffer[..count])?;
        }

        cache.flush()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        drop(cache);
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(cache_path);
        return Err(Box::new(err));
    }

    let status = child.wait()?;

    if let Some(mut err_pipe) = child.stderr.take() {
        let mut err_str = String::new();
        let _ = err_pipe.read_to_string(&mut err_str);
        if !err_str.trim().is_empty() {
            logger::log(&format!("FFmpeg stderr:\n{}", err_str.trim()));
        }
    }

    if !status.success() {
        drop(cache);
        let _ = std::fs::remove_file(cache_path);
        return Err("FFmpeg decoding failed".into());
    }

    let file_size = cache.metadata()?.len();

    let bytes_per_frame = (channels * 2) as u64;

    if file_size == 0 || file_size % bytes_per_frame != 0 {
        drop(cache);
        let _ = std::fs::remove_file(cache_path);
        return Err("Invalid PCM cache".into());
    }

    let total_frames = file_size / bytes_per_frame;

    logger::log(&format!(
        "FFmpeg decoded {:.2} seconds ({} frames, {} bytes)",
        total_frames as f64 / sample_rate as f64,
        total_frames,
        file_size
    ));

    Ok(total_frames)
}
