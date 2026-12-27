//! Times as this computer's clock shows them.
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Seconds since 1970 as `2026/12/27 14:30`.
pub fn local(seconds: u64) -> Option<String> {
    // Windows counts 100 nanoseconds from 1601.
    let ticks = seconds.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let file =
        FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: conversions between local structures.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).ok()?;
    }
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, .. } = here;
    Some(format!("{wYear}/{wMonth}/{wDay} {wHour}:{wMinute:02}"))
}
/// A file size as Explorer rounds it.
pub fn bytes(n: u64) -> String {
    let (mut n, mut unit) = (n as f64, 0);
    while n >= 1000. && unit < 4 {
        n /= 1024.;
        unit += 1
    }
    let name = ["バイト", "KB", "MB", "GB", "TB"][unit];
    if unit == 0 || n >= 100. { format!("{n:.0} {name}") } else { format!("{n:.1} {name}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_and_times_read_well() {
        assert_eq!(bytes(0), "0 バイト");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(300 << 20), "300 MB");
        assert_eq!(bytes(1023 << 20), "1.0 GB");
        // The hour depends on the zone.
        assert!(local(1_798_348_822).unwrap().starts_with("2026/12/2"));
        assert_eq!(local(u64::MAX), None);
    }
}
