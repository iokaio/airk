// SPDX-License-Identifier: Apache-2.0
#[cfg(test)]
mod tests {
    #[test]
    fn route_failure() {
        assert_eq!(1, 2, "intentional fixture failure");
    }

    #[test]
    fn route_background_failure() {
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert_eq!(1, 2, "intentional background fixture failure");
    }
}
