//! A mute token's mute is capped: whoever holds it is not necessarily the owner,
//! so it can hide a problem for weeks, not for the year a session may.

use fleetwatch::config::MUTE_TOKEN_MAX_HOURS;
use fleetwatch::session::{Muter, mute_hours};

#[test]
fn a_token_mute_is_capped_and_a_session_mute_is_not() {
    let token = Muter {
        by: "token:mac".into(),
        token: true,
    };
    let session = Muter {
        by: "owner".into(),
        token: false,
    };
    assert_eq!(mute_hours(&token, 168), 168);
    assert_eq!(mute_hours(&token, 24 * 365), MUTE_TOKEN_MAX_HOURS);
    assert_eq!(mute_hours(&session, 24 * 365), 24 * 365);
}
