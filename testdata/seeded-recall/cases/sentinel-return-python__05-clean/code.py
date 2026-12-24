class SnapshotMissing(Exception):
    pass


def read_snapshot(path):
    try:
        with open(path, "rb") as handle:
            return handle.read()
    except FileNotFoundError as exc:
        raise SnapshotMissing(path) from exc


def restore(path, target):
    try:
        data = read_snapshot(path)
    except SnapshotMissing:
        return False
    target.write(data)
    return True
