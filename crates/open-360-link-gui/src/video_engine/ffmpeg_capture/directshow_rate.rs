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
    fn ffmpeg_round_trips_native_directshow_intervals() {
        for (nominal, interval) in [
            (30, 333_333),
            (30, 333_334),
            (30, 333_666),
            (30, 333_667),
            (60, 166_666),
            (60, 166_667),
            (60, 166_833),
            (60, 166_834),
            (24, 417_083),
            (24, 417_084),
            (25, 400_000),
            (50, 200_000),
        ] {
            let argument = rate_argument(interval, nominal).unwrap();
            let (n, d) = argument.split_once(':').unwrap_or((&argument, "1"));
            let (n, d): (i64, i64) = (n.parse().unwrap(), d.parse().unwrap());
            assert!((1..=1_001_000).contains(&n) && (1..=1_001_000).contains(&d));
            assert_eq!(TICKS_PER_SECOND * d / n, interval, "{argument}");
        }
        assert_eq!(rate_argument(333_333, 30).as_deref(), Some("30"));
        assert_eq!(rate_argument(166_833, 60).as_deref(), Some("60000:1001"));
    }
}
