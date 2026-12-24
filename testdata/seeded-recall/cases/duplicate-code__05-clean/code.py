import time


def _get_with_retry(client, url):
    for attempt in range(3):
        try:
            return client.get(url)
        except ConnectionError:
            time.sleep(attempt + 1)
    raise RuntimeError("giving up on " + url)


def fetch_profile(client, user_id):
    return _get_with_retry(client, f"/users/{user_id}")


def fetch_orders(client, user_id):
    return _get_with_retry(client, f"/users/{user_id}/orders")
