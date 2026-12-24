from shared import normalize

VENDORS = {}


def load_vendor(record, region):
    cleaned = normalize(record)
    cleaned["region"] = region
    VENDORS[cleaned["id"]] = cleaned
    return cleaned
