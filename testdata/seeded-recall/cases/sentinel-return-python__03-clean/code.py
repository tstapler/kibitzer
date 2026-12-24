import json


class SettingsError(Exception):
    pass


def load_settings(path):
    try:
        with open(path) as handle:
            return json.load(handle)
    except (OSError, json.JSONDecodeError) as exc:
        raise SettingsError(f"cannot load {path}") from exc


def worker_count(path):
    try:
        settings = load_settings(path)
    except SettingsError:
        return 1
    return settings.get("workers", 4)
