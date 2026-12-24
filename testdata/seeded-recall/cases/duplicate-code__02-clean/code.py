STORES = {"users": {}, "accounts": {}, "vendors": {}}


def _normalize(record):
    cleaned = {}
    for key, value in record.items():
        if value is None:
            continue
        if isinstance(value, str):
            value = value.strip()
            if not value:
                continue
        cleaned[key.lower()] = value
    if "id" not in cleaned:
        raise ValueError("record has no id")
    return cleaned


def import_user(record):
    cleaned = _normalize(record)
    STORES["users"][cleaned["id"]] = cleaned
    return cleaned


def import_account(record):
    cleaned = _normalize(record)
    STORES["accounts"][cleaned["id"]] = cleaned
    return cleaned


def import_vendor(record):
    cleaned = _normalize(record)
    STORES["vendors"][cleaned["id"]] = cleaned
    return cleaned
