use super::codes::IdentityError;
use super::seal::{SEALED_LEN, new_join_pair, open, public_of, seal, seal_with};

const REQUEST: &str = "00000000-0000-4000-8000-000000000001";

#[test]
fn a_sealed_key_opens_with_the_one_time_secret_only() {
    let (join_secret, join_key) = new_join_pair().unwrap();
    assert_eq!(public_of(&join_secret), join_key);
    let user_secret = [7u8; 32];
    let sealed = seal(&user_secret, &join_key, REQUEST).unwrap();
    assert_eq!(sealed.len(), SEALED_LEN);
    assert_eq!(SEALED_LEN, 104);
    assert_eq!(*open(&sealed, &join_secret, REQUEST).unwrap(), user_secret);
    // The plaintext is not in what travels.
    assert!(!sealed.windows(32).any(|w| w == user_secret));

    let (other_secret, _) = new_join_pair().unwrap();
    for bad in [
        open(&sealed, &other_secret, REQUEST),
        open(
            &sealed,
            &join_secret,
            "00000000-0000-4000-8000-000000000002",
        ),
        open(&sealed[..SEALED_LEN - 1], &join_secret, REQUEST),
    ] {
        assert!(matches!(bad, Err(IdentityError::BadGrant)));
    }
    let mut damaged = sealed.clone();
    damaged[60] ^= 1;
    assert!(matches!(
        open(&damaged, &join_secret, REQUEST),
        Err(IdentityError::BadGrant)
    ));
}

#[test]
fn the_same_inputs_seal_to_the_same_bytes_and_new_ones_do_not() {
    let (_, join_key) = new_join_pair().unwrap();
    let a = seal_with(&[1; 32], &join_key, REQUEST, &[9; 32], [3; 24]).unwrap();
    let b = seal_with(&[1; 32], &join_key, REQUEST, &[9; 32], [3; 24]).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, seal(&[1; 32], &join_key, REQUEST).unwrap());
}

#[test]
fn a_low_order_join_key_is_refused_on_both_sides() {
    // The all-zero point gives an all-zero DH output.
    let zero = [0u8; 32];
    assert!(matches!(
        seal(&[1; 32], &zero, REQUEST),
        Err(IdentityError::BadGrant)
    ));
    let (join_secret, _) = new_join_pair().unwrap();
    let mut sealed = vec![0u8; SEALED_LEN];
    sealed[32..56].copy_from_slice(&[1; 24]);
    assert!(matches!(
        open(&sealed, &join_secret, REQUEST),
        Err(IdentityError::BadGrant)
    ));
}
