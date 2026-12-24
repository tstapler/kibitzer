from dataclasses import dataclass

@dataclass
class AccountForm:
    username: str
    email: str
    display_name: str
    locale: str
    plan: str
    referrer: str


def register_account(req: AccountForm) -> str:
    return f"{req.username}|{req.email}|{req.display_name}|{req.locale}|{req.plan}|{req.referrer}"
