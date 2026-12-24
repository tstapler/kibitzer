def read_snapshot(path):
    try:
        with open(path, "rb") as handle:
            return handle.read()
    except FileNotFoundError:
        return None
    except PermissionError:
        raise


def restore(path, target):
    data = read_snapshot(path)
    if data is None:
        return False
    target.write(data)
    return True
