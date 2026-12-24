VENDORS = {}


def load_vendor(record, region):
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
    cleaned["region"] = region
    VENDORS[cleaned["id"]] = cleaned
    return cleaned
