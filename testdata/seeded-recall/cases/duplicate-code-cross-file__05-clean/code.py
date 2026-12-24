from shared import call_with_retry


def sync_inventory(client):
    return call_with_retry(client.sync, limit=5, delay=2)
