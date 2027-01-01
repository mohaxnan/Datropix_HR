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

/// What a bank in the Kingdom is called today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaudiBank {
    /// Its two digits in an IBAN: one value for a bank that has two, so that it can be filtered by.
    pub code: &'static str,
    /// `None` where no source for the Arabic name was good enough.
    pub name_ar: Option<&'static str>,
    pub name_en: &'static str,
}

/// The bank of a Saudi IBAN, by the two digits after its check digits. `None` for anything else, and for a code that is
/// not in the list: there is no official public list, so only codes seen on the bank's own page or in a real IBAN beside
/// the bank's name, and in a second source, are here (T-0278 S12). For showing only: an unknown code says nothing about
/// the number, and never stops or changes a payment.
pub fn saudi_bank(iban: &str) -> Option<SaudiBank> {
    if !is_saudi_with_checksum(iban) {
        return None;
    }
    let (code, name_ar, name_en) = match &iban[4..6] {
        "05" => ("05", Some("مصرف الإنماء"), "Alinma Bank"),
        // 40 was Samba Financial Group, which is part of this bank since 2021.
        "10" | "40" => (
            "10",
            Some("البنك الأهلي السعودي"),
            "Saudi National Bank (SNB)",
        ),
        "15" => ("15", Some("بنك البلاد"), "Bank Albilad"),
        "20" => ("20", Some("بنك الرياض"), "Riyad Bank"),
        "30" => (
            "30",
            Some("البنك العربي الوطني"),
            "Arab National Bank (ANB)",
        ),
        "45" => ("45", Some("البنك السعودي الأول"), "Saudi Awwal Bank (SAB)"),
        "55" => (
            "55",
            Some("البنك السعودي الفرنسي"),
            "Banque Saudi Fransi (BSF)",
        ),
        "60" => ("60", Some("بنك الجزيرة"), "Bank Aljazira"),
        "65" => (
            "65",
            Some("البنك السعودي للاستثمار"),
            "The Saudi Investment Bank (SAIB)",
        ),
        "78" => ("78", Some("بنك إس تي سي"), "STC Bank"),
        "80" => ("80", Some("مصرف الراجحي"), "Al Rajhi Bank"),
        // Branches of foreign banks: their Arabic names are not confirmed.
        "86" => ("86", None, "JPMorgan Chase Bank"),
        "95" => ("95", None, "Emirates NBD"),
        _ => return None,
    };
    Some(SaudiBank {
        code,
        name_ar,
        name_en,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic Saudi IBAN of the bank `code` with valid check digits.
    fn iban_of(code: &str) -> String {
        (2..=98)
            .map(|check| format!("SA{check:02}{code}000000000000001234"))
            .find(|iban| checksum_ok(iban))
            .unwrap()
    }

    #[test]
    fn the_bank_of_each_known_code() {
        for (code, ar, en) in [
            ("05", Some("مصرف الإنماء"), "Alinma Bank"),
            (
                "10",
                Some("البنك الأهلي السعودي"),
                "Saudi National Bank (SNB)",
            ),
            ("15", Some("بنك البلاد"), "Bank Albilad"),
            ("20", Some("بنك الرياض"), "Riyad Bank"),
            (
                "30",
                Some("البنك العربي الوطني"),
                "Arab National Bank (ANB)",
            ),
            (
                "40",
                Some("البنك الأهلي السعودي"),
                "Saudi National Bank (SNB)",
            ),
            ("45", Some("البنك السعودي الأول"), "Saudi Awwal Bank (SAB)"),
            (
                "55",
                Some("البنك السعودي الفرنسي"),
                "Banque Saudi Fransi (BSF)",
            ),
            ("60", Some("بنك الجزيرة"), "Bank Aljazira"),
            (
                "65",
                Some("البنك السعودي للاستثمار"),
                "The Saudi Investment Bank (SAIB)",
            ),
            ("78", Some("بنك إس تي سي"), "STC Bank"),
            ("80", Some("مصرف الراجحي"), "Al Rajhi Bank"),
            ("86", None, "JPMorgan Chase Bank"),
            ("95", None, "Emirates NBD"),
        ] {
            let bank = saudi_bank(&iban_of(code)).unwrap();
            assert_eq!((bank.name_ar, bank.name_en), (ar, en), "{code}");
        }
    }

    #[test]
    fn no_bank_without_a_known_code_in_a_valid_saudi_iban() {
        // Every other code, those of a single source or in doubt among them.
        let known = [5, 10, 15, 20, 30, 40, 45, 55, 60, 65, 78, 80, 86, 95];
        for code in (0..100).filter(|code| !known.contains(code)) {
            assert_eq!(saudi_bank(&iban_of(&format!("{code:02}"))), None, "{code}");
        }
        for other in [
            "SA4420000001234567891235",
            "SA44 2000 0001 2345 6789 1234",
            "GB82WEST12345698765432",
            "80000000000000000000",
            "SA80",
            "",
            "مصرف",
        ] {
            assert_eq!(saudi_bank(other), None, "{other}");
        }
    }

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
