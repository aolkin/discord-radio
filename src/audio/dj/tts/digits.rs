pub fn file_name(prefix: &str, encoding: &str, digit: char) -> String {
    format!("{prefix}{encoding}_{digit}.wav")
}

pub fn required_files(prefix: &str, encoding: &str, digits: &str) -> Vec<String> {
    digits
        .chars()
        .map(|digit| file_name(prefix, encoding, digit))
        .collect()
}

pub fn byte_digits(byte: u8, digits: &str) -> [char; 2] {
    let radix = digits.len() as u8;
    let digit = |value: u8| digits.as_bytes()[usize::from(value)] as char;
    [digit(byte / radix), digit(byte % radix)]
}
