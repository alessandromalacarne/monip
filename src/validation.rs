use chrono::NaiveDate;

pub fn normalize_name(field: &str, value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_date(value: &str) -> Result<String, String> {
    let parsed = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| format!("invalid date: {value} (expected YYYY-MM-DD)"))?;
    if parsed.format("%Y-%m-%d").to_string() != value {
        return Err(format!("invalid date: {value} (expected YYYY-MM-DD)"));
    }
    Ok(value.to_string())
}
