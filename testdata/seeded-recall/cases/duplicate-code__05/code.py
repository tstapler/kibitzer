import time


def fetch_profile(client, user_id):
    url = f"/users/{user_id}"
    for attempt in range(3):
        try:
            return client.get(url)
        except ConnectionError:
            time.sleep(attempt + 1)
    raise RuntimeError("giving up on " + url)


def fetch_orders(client, user_id):
    url = f"/users/{user_id}/orders"
    for attempt in range(3):
        try:
            return client.get(url)
        except ConnectionError:
            time.sleep(attempt + 1)
    raise RuntimeError("giving up on " + url)
