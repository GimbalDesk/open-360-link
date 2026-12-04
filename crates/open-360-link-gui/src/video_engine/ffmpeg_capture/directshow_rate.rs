pub(super) const TICKS_PER_SECOND: i64 = 10_000_000;

/// FFmpeg dshow truncates 10,000,000 * denominator / numerator to 100ns ticks.
/// av_parse_video_rate limits both rational components to 1,001,000. Find a
/// bounded fraction that survives both operations, including rounded NTSC periods.
pub(super) fn rate_argument(interval: i64, nominal: u32) -> Option<String> {
    const LIMIT: i64 = 1_001_000;
    let fps = i64::from(nominal);
    if interval <= 0 || fps == 0 {
        return None;
    }
    if TICKS_PER_SECOND / fps == interval {
        return Some(fps.to_string());
    }
    if TICKS_PER_SECOND * 1001 / (fps * 1000) == interval {
        return Some(format!("{}:1001", fps * 1000));
    }
    for den in 1..=LIMIT {
        let ticks = TICKS_PER_SECOND * den;
        // Largest numerator whose corresponding period is at least 'interval'.
        let num = ticks / interval;
        if num > LIMIT {
            break;
        }
        if num > 0 && ticks / num == interval {
            return Some(format!("{num}:{den}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires FFmpeg"]
    fn ffmpeg_accepts_exact_directshow_frame_intervals() {
        for (nominal, interval) in [(30, 333_333), (60, 166_833), (24, 417_084)] {
            let argument = rate_argument(interval, nominal).unwrap();
            let output = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-f", "lavfi", "-i", "color=s=16x8", "-r"])
                .arg(&argument)
                .args(["-frames:v", "1", "-f", "yuv4mpegpipe", "-"])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let header = output.stdout.split(|byte| *byte == b'\n').next().unwrap();
            let rate = std::str::from_utf8(header)
                .unwrap()
                .split_whitespace()
                .find_map(|field| field.strip_prefix('F'))
                .unwrap();
            let (n, d) = rate.split_once(':').unwrap();
            let (n, d): (i64, i64) = (n.parse().unwrap(), d.parse().unwrap());
            assert_eq!(TICKS_PER_SECOND * d / n, interval, "{argument}");
        }
    }
}
