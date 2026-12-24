STORES = {}


def load_user(record):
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
    STORES[cleaned["id"]] = cleaned
    return cleaned
