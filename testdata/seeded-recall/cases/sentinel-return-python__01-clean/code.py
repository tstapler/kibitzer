class InvalidPortError(ValueError):
    pass


def parse_port(text):
    try:
        port = int(text.strip())
    except ValueError as exc:
        raise InvalidPortError(f"not a number: {text!r}") from exc
    if port < 1 or port > 65535:
        raise InvalidPortError(f"out of range: {port}")
    return port


def bind_address(host, raw_port):
    return f"{host}:{parse_port(raw_port)}"
