use chrono::{DateTime, Utc};

/// Format a timestamp as a short, human-readable relative time.
pub trait RelativeTime {
    /// e.g. `"Just now"` (< 1 min), `"15m"`, `"2d"`. Falls back to the original
    /// string if it isn't valid RFC 3339.
    fn relative_time(&self) -> String;
}

impl RelativeTime for str {
    fn relative_time(&self) -> String {
        let Ok(then) = DateTime::parse_from_rfc3339(self) else {
            return self.to_string();
        };
        let seconds = (Utc::now() - then.with_timezone(&Utc)).num_seconds().max(0);
        match seconds {
            s if s < 60 => "Just now".to_string(),
            s if s < 3_600 => format!("{}m", s / 60),
            s if s < 86_400 => format!("{}h", s / 3_600),
            s if s < 604_800 => format!("{}d", s / 86_400),
            s if s < 2_592_000 => format!("{}w", s / 604_800),
            s if s < 31_536_000 => format!("{}mo", s / 2_592_000),
            s => format!("{}y", s / 31_536_000),
        }
    }
}
