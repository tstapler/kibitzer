def register_account(username: str, email: str, display_name: str, locale: str, plan: str, referrer: str) -> str:
    return f"{username}|{email}|{display_name}|{locale}|{plan}|{referrer}"
