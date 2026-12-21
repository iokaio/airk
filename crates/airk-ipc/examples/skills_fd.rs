// SPDX-License-Identifier: Apache-2.0
//! Run one ordinary personal-skills operation at a time in a private profile.
#[cfg(all(target_os = "linux", feature = "test-support"))]
fn main() -> anyhow::Result<()> {
    use airk_core::personal_skills::{SkillApply, SkillOperation, SkillSelection};
    use airk_ipc::personal_skills::{PersonalSkills, Profile};
    use anyhow::{anyhow, ensure};
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    let args: Vec<_> = std::env::args().skip(1).collect();
    let [root, client, shared, action] = args.as_slice() else {
        anyhow::bail!("usage: skills_fd PRIVATE_PROFILE CLIENT true|false ACTION");
    };
    let root = PathBuf::from(root).canonicalize()?;
    let home = root.join("home");
    let state = root.join("state");
    ensure!(
        home.is_dir() && state.is_dir(),
        "private profile is missing"
    );
    let operation = SkillOperation {
        client: serde_json::from_value(serde_json::Value::String(client.clone()))?,
        shared: shared.parse()?,
        action: serde_json::from_value(serde_json::Value::String(action.clone()))?,
        selection: SkillSelection::All {},
    };
    let skills = PersonalSkills::of_release(Profile::private(home), state);
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after the epoch")
            .as_millis() as u64
    };
    let review = skills
        .preview(&operation, now())
        .map_err(|error| anyhow!("{}: {}", error.code, error.message))?;
    let request = SkillApply::new(operation, review.request_id, review.confirm);
    let result = skills
        .apply(&request, &now, &|| true)
        .map_err(|error| anyhow!("{}: {}", error.code, error.message))?;
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}

#[cfg(not(all(target_os = "linux", feature = "test-support")))]
fn main() {
    eprintln!("This probe requires Linux and the test-support profile constructor.");
    std::process::exit(2);
}
