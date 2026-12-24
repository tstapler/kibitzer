import json
import logging

log = logging.getLogger(__name__)


def load_settings(path):
    try:
        with open(path) as handle:
            return json.load(handle)
    except (OSError, json.JSONDecodeError) as exc:
        log.warning("cannot load %s: %s", path, exc)
        return None


def worker_count(path):
    settings = load_settings(path)
    if settings is None:
        return 1
    return settings.get("workers", 4)
