from shared import normalize

STORES = {}


def load_user(record):
    cleaned = normalize(record)
    STORES[cleaned["id"]] = cleaned
    return cleaned
