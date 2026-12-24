pub struct AccountForm {
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub locale: String,
    pub plan: String,
    pub referrer: String,
}

pub fn register_account(req: &AccountForm) -> String {
    return format!("{}|{}|{}|{}|{}|{}", req.username, req.email, req.display_name, req.locale, req.plan, req.referrer);
}
