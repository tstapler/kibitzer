pub fn register_account(username: &str, email: &str, display_name: &str, locale: &str, plan: &str, referrer: &str) -> String {
    return format!("{}|{}|{}|{}|{}|{}", username, email, display_name, locale, plan, referrer);
}
