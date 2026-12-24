def parse_port(text):
    try:
        port = int(text.strip())
    except ValueError:
        return -1
    if port < 1 or port > 65535:
        return -1
    return port


def bind_address(host, raw_port):
    port = parse_port(raw_port)
    if port == -1:
        return None
    return f"{host}:{port}"
