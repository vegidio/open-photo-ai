//! The source's IPTC without where the photograph was taken, read just far enough to tell its datasets apart.
//!
//! IPTC-IIM is a run of datasets, each `0x1C`, its record and dataset numbers, a 16-bit big-endian length and that many
//! bytes; a length with its top bit set instead says how many of the following bytes hold the length. Nothing else
//! about a dataset is looked at, and the ones kept are copied as they are.

/// The place datasets of the application record (2): content location code and name, city, sub-location,
/// province or state, and country code and name.
const LOCATION: [u8; 7] = [26, 27, 90, 92, 95, 100, 101];

/// `block` without its place datasets.
///
/// # Errors
///
/// Why the block cannot be read: a dataset that does not start with `0x1C`, or one that runs past the end. Zeros after
/// the last dataset are padding and are dropped.
pub(super) fn without_location(block: &[u8]) -> Result<Vec<u8>, String> {
    let mut kept = Vec::with_capacity(block.len());
    let mut rest = block;
    while !rest.is_empty() && !rest.iter().all(|&byte| byte == 0) {
        let &[0x1C, record, dataset, high, low, ..] = rest else {
            return Err(format!("a dataset at byte {} is not one", block.len() - rest.len()));
        };
        let (header, length) = match u16::from_be_bytes([high, low]) {
            short if short & 0x8000 == 0 => (5, usize::from(short)),
            extended => {
                let count = usize::from(extended & 0x7FFF);
                let digits = rest.get(5..5 + count).filter(|_| count <= std::mem::size_of::<usize>());
                let digits = digits.ok_or("a dataset's extended length is unreadable")?;
                (5 + count, digits.iter().fold(0, |length, &digit| length << 8 | usize::from(digit)))
            }
        };
        let past = "a dataset runs past the end of the block";
        let end = header.checked_add(length).ok_or(past)?;
        let dataset_bytes = rest.get(..end).ok_or(past)?;
        if !(record == 2 && LOCATION.contains(&dataset)) {
            kept.extend_from_slice(dataset_bytes);
        }
        rest = &rest[end..];
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dataset(record: u8, number: u8, value: &str) -> Vec<u8> {
        let length = u16::try_from(value.len()).unwrap().to_be_bytes();
        [&[0x1C, record, number, length[0], length[1]][..], value.as_bytes()].concat()
    }

    #[test]
    fn the_place_datasets_go_and_the_others_are_kept_as_they_were() {
        let caption = dataset(2, 120, "The harbour at dawn");
        let keywords = dataset(2, 25, "harbour");
        let envelope = dataset(1, 90, "\x1b%G");
        let block = [
            envelope.clone(),
            dataset(2, 90, "Boston"),
            caption.clone(),
            dataset(2, 92, "Back Bay"),
            dataset(2, 95, "MA"),
            dataset(2, 100, "USA"),
            dataset(2, 101, "United States"),
            keywords.clone(),
            dataset(2, 26, "code"),
            dataset(2, 27, "name"),
        ]
        .concat();

        assert_eq!(without_location(&block).unwrap(), [envelope, caption, keywords].concat());
    }

    #[test]
    fn an_extended_length_is_read() {
        let value = vec![b'x'; 70_000];
        let length = u32::try_from(value.len()).unwrap().to_be_bytes();
        let long = [&[0x1C, 2, 120, 0x80, 4][..], &length, &value].concat();
        let block = [long.clone(), dataset(2, 90, "Boston")].concat();

        assert_eq!(without_location(&block).unwrap(), long);
    }

    #[test]
    fn padding_after_the_last_dataset_is_dropped() {
        let caption = dataset(2, 120, "Caption");
        let padded = [caption.clone(), vec![0, 0]].concat();

        assert_eq!(without_location(&padded).unwrap(), caption);
    }

    #[test]
    fn a_block_that_cannot_be_read_is_refused() {
        let cut_short = dataset(2, 120, "Caption")[..8].to_vec();
        for block in [b"not IPTC".to_vec(), cut_short, vec![0x1C, 2, 120, 0x80, 9]] {
            assert!(without_location(&block).is_err(), "{block:?}");
        }
    }
}
