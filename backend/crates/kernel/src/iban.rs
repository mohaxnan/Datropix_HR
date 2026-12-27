//! IBAN check digits (ISO 13616: the number with its first four characters moved to the end, letters as 10–35,
//! is 1 modulo 97). One copy for every crate that checks an account number (T-0116 s818-3).

/// True when `value` (compact, upper case: no spaces) has valid IBAN check digits. Any other character is false.
pub fn checksum_ok(value: &str) -> bool {
    if value.len() < 5
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
    {
        return false;
    }
    let (head, tail) = value.split_at(4);
    let mut remainder: u32 = 0;
    for byte in tail.bytes().chain(head.bytes()) {
        let number = if byte.is_ascii_digit() {
            u32::from(byte - b'0')
        } else {
            u32::from(byte - b'A') + 10
        };
        remainder = if number >= 10 {
            (remainder * 100 + number) % 97
        } else {
            (remainder * 10 + number) % 97
        };
    }
    remainder == 1
}

/// A Saudi IBAN (`SA` then 22 digits) with valid check digits; `value` compact and upper case.
pub fn is_saudi_with_checksum(value: &str) -> bool {
    value.len() == 24
        && value.starts_with("SA")
        && value[2..].bytes().all(|b| b.is_ascii_digit())
        && checksum_ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_digits() {
        // Synthetic numbers with valid check digits (ISO 13616 examples).
        assert!(checksum_ok("GB82WEST12345698765432"));
        assert!(checksum_ok("SA0380000000608010167519"));
        assert!(!checksum_ok("GB82WEST12345698765433"));
        assert!(!checksum_ok("GB8"));
        assert!(!checksum_ok("gb82west12345698765432"));
        assert!(is_saudi_with_checksum("SA4420000001234567891234"));
        assert!(!is_saudi_with_checksum("SA4420000001234567891235"));
        assert!(!is_saudi_with_checksum("GB82WEST12345698765432"));
    }
}
