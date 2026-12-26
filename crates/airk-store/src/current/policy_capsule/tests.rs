// SPDX-License-Identifier: Apache-2.0
use super::*;

/// A capsule that AIRK 1.10.2 wrote. It must keep its bytes, and its receipt
/// must still name the policy that it holds.
#[test]
fn a_capsule_of_an_earlier_version_keeps_its_bytes() -> Result<()> {
    let written = include_str!("fixtures/policy-capsule-1.10.2.json").trim_end();
    let capsule = serde_json::from_str::<PolicyCapsule>(written)?;
    capsule.validate()?;
    assert_eq!(serde_json::to_string(&capsule)?, written);
    assert_eq!(
        capsule.policy.identity()?.to_string(),
        "9e2774139bf5bedd5ac1a947606144fc45696f78ba7e785023465d21104d2167"
    );
    Ok(())
}
